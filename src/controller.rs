//! The background worker between the window and everything that blocks:
//! sign-in, session checks, installs and launches. One thread processes
//! `Command`s strictly in order, which also serialises installs.
//!
//! `Event`s carry only plain user-facing text and non-secret data: every
//! message is built from an error's `Display`, which never includes a secret
//! or a response body.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::accounts::{AccountError, Accounts, SessionStatus};
use crate::auth::AuthError;
use crate::auth::api::{AuthApi, Character};
use crate::auth::idtoken::JwksSource;
use crate::auth::login::LoginAttempt;
use crate::clients::ahead::{self, Stopper, Why};
use crate::clients::download::DownloadError;
use crate::clients::game_log::{Cause, End, Ending, GameLog, Logs};
use crate::clients::hdos::HdosError;
use crate::clients::launch::{Ended, Front, LaunchError, LaunchIdentity, Running, Stop, Way};
use crate::clients::rs3::install::InstallOutcome;
use crate::clients::rs3::{Rs3Error, World};
use crate::clients::runelite::RuneLiteError;
use crate::clients::wrapper::Wrapper;
use crate::clients::{Client, Launcher, Program, Rs3Installer, RuneLite, Step};
use crate::ipc::{HelperRequest, HelperResponse};
use crate::log;
use crate::platform::{self, LOGIN_START_MESSAGE, RS3_DOWNLOAD_SIZE, RS3_ENTRY, STORE_MESSAGE};
use crate::settings::{AccountEntry, Settings, SettingsError};
use crate::store::{SecretStore, StoreError};
use crate::verify::VerifyError;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    AddAccount,
    ReSignIn {
        sub: String,
    },
    Remove {
        sub: String,
    },
    LaunchRuneLite {
        sub: String,
        character_id: String,
        /// The user's own, instead of the official one.
        jar: Option<PathBuf>,
        wrapper: Wrapper,
    },
    LaunchHdos {
        sub: String,
        character_id: String,
        wrapper: Wrapper,
    },
    LaunchRs3 {
        sub: String,
        character_id: String,
        world: World,
        wrapper: Wrapper,
    },
    /// Jagex's own client, instead of RuneLite.
    LaunchOldSchool {
        sub: String,
        character_id: String,
        wrapper: Wrapper,
    },
    /// Opens RuneLite's own launch options, which all accounts share.
    ConfigureRuneLite,
    UpdateRs3,
    UpdateOldSchool,
    SetRuneLiteApp {
        path: Option<PathBuf>,
    },
    /// Whether to look for updates by itself while there is nothing to do.
    KeepReady(bool),
    /// Looks now: for this client, also when it isn't there yet, or for all
    /// that are. Like what it does by itself, this only gives `Event::Ahead`.
    GetReady(Option<Client>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    AccountsChanged(Vec<AccountEntry>),
    /// The non-account settings the Settings window shows.
    SettingsChanged {
        /// The user's explicit choice, if any.
        runelite_app: Option<PathBuf>,
        /// Where a launch would find RuneLite right now (same lookup as a
        /// launch), or `None` if it would not.
        runelite_found: Option<PathBuf>,
        /// The version of Lodestone's own copy, where it keeps one.
        runelite_version: Option<String>,
        rs3_version: Option<String>,
        old_school_version: Option<String>,
    },
    Busy(String),
    Progress(f32),
    Info(String),
    Error(String),
    GameStarted {
        character_id: String,
        id: u64,
        character: String,
        client: &'static str,
        /// Where the system lets one program show another.
        front: Option<Front>,
        stop: Stop,
        /// The name of its log.
        log: Option<String>,
    },
    /// The program behind `GameStarted` ended.
    GameClosed {
        id: u64,
        end: End,
    },
    /// How it goes with a client that is updated ahead of time.
    Ahead {
        client: Client,
        state: ahead::State,
    },
    Idle,
}

pub type HelperFn = Box<dyn Fn(&HelperRequest) -> HelperResponse + Send>;

pub struct Deps {
    pub store: Box<dyn SecretStore>,
    pub api: Box<dyn AuthApi>,
    pub jwks: Box<dyn JwksSource + Send>,
    pub rs3: Box<dyn Rs3Installer>,
    /// Where Jagex has a client for Old School.
    pub old_school: Option<Box<dyn Rs3Installer>>,
    pub launcher: Box<dyn Launcher>,
    pub helper: HelperFn,
    pub settings_path: PathBuf,
    /// Holds the RS3 install, and a folder with the Old School one.
    pub rs3_dir: PathBuf,
    /// The user's home folder, for RuneLite and HDOS.
    pub home: PathBuf,
    /// What games print.
    pub logs: Logs,
    pub now: Box<dyn Fn() -> i64 + Send>,
    /// Stops what is downloaded ahead of time.
    pub stopper: Stopper,
    /// Whether to look for updates by itself.
    pub keep_ready: bool,
    /// How long nothing must happen before it does.
    pub quiet: Duration,
}

/// Between two looks for updates, in seconds.
const LOOK_AGAIN: i64 = 4 * 60 * 60;
/// When there was no answer.
const TRY_AGAIN: i64 = 30 * 60;
/// When what was downloaded was no good.
const DAY: i64 = 24 * 60 * 60;
/// How many times `quiet` the worker sleeps when there is nothing to look for.
const ASLEEP: u32 = 20;

/// Starts the worker. It first reports the current accounts and settings,
/// then handles each command in order, ending every one with `Event::Idle`,
/// but not those about updates ahead of time. Those it also gets by itself.
/// The worker stops when the command sender is dropped. `wake` is called
/// after every event, so the window doesn't have to keep looking.
pub fn spawn(
    deps: Deps,
    wake: impl Fn() + Send + Sync + 'static,
) -> (Sender<Command>, Receiver<Event>, Finish) {
    let (cmd_tx, cmd_rx) = channel::<Command>();
    let (ev_tx, ev_rx) = channel::<Event>();
    let signing_in = Arc::new(AtomicBool::new(false));
    let finish_signing_in = signing_in.clone();
    let renewing = Arc::new(Mutex::new(()));
    let finish_renewing = renewing.clone();
    let stopper = deps.stopper.clone();
    let thread = std::thread::Builder::new()
        .name("lodestone-worker".into())
        .spawn(move || {
            let worker = Worker {
                keeps_ready: Cell::new(deps.keep_ready),
                look_at: Cell::new(i64::MIN),
                not_before: RefCell::default(),
                owed: RefCell::default(),
                playing: Arc::default(),
                deps,
                events: Events {
                    to: ev_tx,
                    wake: Arc::new(wake),
                },
                games: Cell::new(0),
                signing_in,
                renewing,
            };
            worker.startup();
            loop {
                let cmd = match cmd_rx.recv_timeout(worker.sleeps()) {
                    Ok(cmd) => cmd,
                    Err(RecvTimeoutError::Timeout) => {
                        worker.deps.logs.limit_left();
                        worker.get_ready_by_itself();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                let is_silent = matches!(cmd, Command::KeepReady(_) | Command::GetReady(_));
                // The window asked for room before it sent any other.
                if !is_silent {
                    worker.deps.stopper.has_room();
                }
                // A bug in one command must not take the worker down with it.
                // The worker holds no state between commands (settings are
                // re-read each time), so carrying on after a panic is safe.
                let handled = catch_unwind(AssertUnwindSafe(|| worker.handle(cmd)));
                if handled.is_err() {
                    worker.emit(Event::Error(
                        "Something went wrong; please try again".into(),
                    ));
                }
                if !is_silent {
                    worker.emit(Event::Idle);
                }
            }
        })
        .expect("spawning the worker thread");
    let finish = Finish {
        thread,
        signing_in: finish_signing_in,
        renewing: finish_renewing,
        stopper,
    };
    (cmd_tx, ev_rx, finish)
}

/// The end of the worker, for after the window has closed.
pub struct Finish {
    thread: JoinHandle<()>,
    signing_in: Arc<AtomicBool>,
    renewing: Arc<Mutex<()>>,
    stopper: Stopper,
}

impl Finish {
    /// Gives the worker a moment to end what it is doing, such as starting a
    /// game or saving a renewed login. Drop the command sender first. Doesn't
    /// wait for someone who is still signing in.
    pub fn wait(self, at_most: Duration) {
        let end = Instant::now() + at_most;
        self.stopper.close();
        while !self.thread.is_finished()
            && !self.signing_in.load(Ordering::Relaxed)
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Jagex may have ended the old login already, so the new one must be
        // saved, however long that takes. From now on none is renewed.
        std::mem::forget(self.renewing.lock());
    }
}

#[derive(Clone)]
struct Events {
    to: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Events {
    fn send(&self, e: Event) {
        // The window may already be gone; nothing to do then.
        let _ = self.to.send(e);
        (self.wake)();
    }
}

struct Worker {
    deps: Deps,
    events: Events,
    /// How many games were started, to tell them apart.
    games: Cell<u64>,
    /// While the sign-in window is open.
    signing_in: Arc<AtomicBool>,
    renewing: Arc<Mutex<()>>,
    /// Whether it looks for updates by itself, and when it does so next.
    keeps_ready: Cell<bool>,
    look_at: Cell<i64>,
    /// Those that must not be looked for by itself until then: the user paused
    /// them, or what was downloaded was no good.
    not_before: RefCell<BTreeMap<Client, i64>>,
    /// The user asked for the newest of these and doesn't have it yet, so that
    /// it must not matter when Lodestone last looked.
    owed: RefCell<BTreeSet<Client>>,
    /// How many games are open.
    playing: Arc<AtomicUsize>,
}

/// A failure already turned into the text the user sees.
struct Shown(String);

impl From<String> for Shown {
    fn from(s: String) -> Self {
        Shown(s)
    }
}

impl From<&str> for Shown {
    fn from(s: &str) -> Self {
        Shown(s.to_owned())
    }
}

impl From<SettingsError> for Shown {
    fn from(e: SettingsError) -> Self {
        Shown(match e {
            SettingsError::Io(e) => {
                log::note("using the settings file", &e);
                format!(
                    "Lodestone’s settings can’t be read or saved — {}",
                    disk_advice(&e)
                )
            }
            // Names a folder of the user's, so only the window shows it.
            SettingsError::Invalid(_) => e.to_string(),
        })
    }
}

impl From<AccountError> for Shown {
    fn from(e: AccountError) -> Self {
        Shown(match e {
            AccountError::Store(e) => return e.into(),
            AccountError::Auth(e) => return e.into(),
            AccountError::NotFound => e.to_string(),
        })
    }
}

impl From<AuthError> for Shown {
    fn from(e: AuthError) -> Self {
        Shown(match e {
            // Also a refusal can come from what stands in front of Jagex's
            // servers, which may only dislike the user's VPN.
            AuthError::Http { .. } | AuthError::Offline => {
                log::note("signing in", &e);
                UNREACHABLE.into()
            }
            AuthError::WrongClock | AuthError::JwksUnavailable => format!("Sign-in failed: {e}"),
            _ => {
                log::note("signing in", &e);
                format!("Sign-in failed: {e} — try again")
            }
        })
    }
}

impl From<StoreError> for Shown {
    fn from(e: StoreError) -> Self {
        log::note("using the saved logins", &e);
        Shown(match e {
            StoreError::Unavailable(what_to_do) => what_to_do.into(),
            _ => STORE_MESSAGE.into(),
        })
    }
}

/// What is downloaded for it. RuneLite for macOS comes with its own Java.
const RUNELITE: &str = if platform::CHOOSES_RUNELITE {
    "RuneLite"
} else {
    "RuneLite and Java"
};

const UNREACHABLE: &str = "Jagex can’t be reached — check your connection, any VPN and your computer’s clock, and try again";

fn launch_message(e: &LaunchError) -> String {
    match e {
        LaunchError::Verify(e @ VerifyError::OwnSettings) => {
            format!("RuneLite’s options didn’t open: {e}")
        }
        LaunchError::Verify(inner) => format!("Refusing to launch: {inner}"),
        LaunchError::InvalidRuneLiteOverride => {
            "The RuneLite you chose in Settings isn't valid — choose it again or click Use official"
                .into()
        }
        LaunchError::RuneLite(e) => runelite_message(e),
        LaunchError::Hdos(e) => hdos_message(e),
        LaunchError::Spawn(cause) => format!(
            "Couldn’t start the game ({cause}) — allow it in your antivirus if that blocks it, and try again"
        ),
        _ => e.to_string(),
    }
}

/// The causes that `launch_message` leaves out. Others may name a folder of
/// the user's, and the window shows them in full.
fn log_launch(e: &LaunchError) {
    if let Some((what, cause)) = launch_cause(e) {
        log::note(what, &cause);
    }
}

fn launch_cause(e: &LaunchError) -> Option<(&'static str, String)> {
    Some(match e {
        LaunchError::Spawn(cause) => ("starting a game", cause.clone()),
        LaunchError::RuneLite(RuneLiteError::Download(e)) => ("getting RuneLite", e.to_string()),
        LaunchError::RuneLite(RuneLiteError::Io(e)) => ("preparing RuneLite", e.to_string()),
        LaunchError::RuneLite(
            e @ (RuneLiteError::WrongChecksum(_)
            | RuneLiteError::NoChecksum(_)
            | RuneLiteError::Malformed(_)
            | RuneLiteError::UnsafePath(_)
            | RuneLiteError::Archive(_)),
        ) => ("checking RuneLite", e.to_string()),
        // The rest of its text names a folder of the user's.
        LaunchError::Verify(VerifyError::BadSignature { detail, .. })
        | LaunchError::RuneLite(RuneLiteError::Options(VerifyError::BadSignature {
            detail, ..
        })) => ("checking a game", detail.clone()),
        LaunchError::Copy(e) => ("copying a game", e.to_string()),
        // None of these names a folder or the login.
        LaunchError::Hdos(e) => ("starting HDOS", e.to_string()),
        _ => return None,
    })
}

/// What to do about a file that can't be read or written.
fn disk_advice(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            "your disk is full, make some room and try again".into()
        }
        ErrorKind::PermissionDenied => {
            "access was denied, check whether your antivirus program blocks it".into()
        }
        _ => format!("check your free disk space and antivirus program ({e})"),
    }
}

fn runelite_message(e: &RuneLiteError) -> String {
    match e {
        RuneLiteError::Download(DownloadError::Http(_) | DownloadError::NotFound(_)) => {
            "Couldn't download RuneLite — check your connection or try again later".into()
        }
        RuneLiteError::Io(e) => format!("Couldn't install or start RuneLite — {}", disk_advice(e)),
        RuneLiteError::Home(_)
        | RuneLiteError::HomeUnusable(_)
        | RuneLiteError::OwnJarGone
        | RuneLiteError::UnreadableOwnJar
        | RuneLiteError::Options(_)
        | RuneLiteError::UnreadableUserFolder => format!("Can't start RuneLite: {e}"),
        _ => format!("Refusing to install RuneLite: {e}"),
    }
}

fn hdos_message(e: &HdosError) -> String {
    match e {
        HdosError::Download(DownloadError::Http(_))
        | HdosError::Java(RuneLiteError::Download(DownloadError::Http(_))) => {
            "Couldn't download HDOS — check your connection or try again later".into()
        }
        HdosError::Io(e) | HdosError::Java(RuneLiteError::Io(e)) => {
            format!("Couldn't install or start HDOS — {}", disk_advice(e))
        }
        // Lodestone knows only one version of its launcher.
        HdosError::Download(DownloadError::NotFound(_))
        | HdosError::Java(RuneLiteError::Download(DownloadError::NotFound(_))) => {
            "Couldn't download HDOS — update Lodestone, or try again later".into()
        }
        HdosError::Busy => e.to_string(),
        HdosError::Download(_) => format!("Refusing to install HDOS: {e}"),
        _ => format!("Can't start HDOS: {e}"),
    }
}

fn install_message(game: &str, e: &Rs3Error) -> String {
    match e {
        Rs3Error::Verify(_) => format!("Refusing to install {game}: {e}"),
        Rs3Error::Http(_) => {
            format!("Couldn't download {game} — check your connection or try again later")
        }
        Rs3Error::Io(e) => format!("Couldn't install {game} — {}", disk_advice(e)),
        _ => format!(
            "Couldn't install {game} ({}) — try again",
            install_reason(e)
        ),
    }
}

/// A short, user-facing class for why an update did not happen.
fn install_reason(e: &Rs3Error) -> &'static str {
    match e {
        Rs3Error::Http(_) => "network problem",
        Rs3Error::Malformed(_)
        | Rs3Error::BadUrl(_)
        | Rs3Error::UnsafePath(_)
        | Rs3Error::TooLarge(_) => "unexpected update data",
        Rs3Error::DigestMismatch | Rs3Error::SizeMismatch { .. } => "download was corrupted",
        Rs3Error::Io(_) | Rs3Error::RestoreFailed { .. } => "disk problem",
        Rs3Error::Verify(_) => "the download failed verification",
    }
}

/// Nobody played it yet.
const AT_ONCE: Duration = Duration::from_secs(10);

/// Whether a game stopped by itself. When in doubt it didn't.
fn how_it_ended(client: Client, ended: &Ended, cause: Option<Cause>) -> End {
    // Jagex's own clients may end with a fault after a normal game.
    let is_java = matches!(client, Client::RuneLite | Client::Hdos);
    let has_failed = ended
        .failure
        .as_ref()
        .is_some_and(|f| ended.after < AT_ONCE || f.is_crash && is_java);
    let ending = if ended.stopped {
        Ending::Stopped
    } else if has_failed || cause.is_some() {
        Ending::ByItself
    } else {
        Ending::Normal
    };
    End {
        seconds: ended.after.as_secs(),
        ending,
        cause,
    }
}

/// One open game, in a count of them.
struct Playing(Arc<AtomicUsize>);

impl Playing {
    fn one_more(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count.clone())
    }
}

/// Also when a thread that watched a game panics.
impl Drop for Playing {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Why there is no newer client.
struct Trouble {
    is_network: bool,
    /// For who asked for it.
    text: String,
}

impl From<Shown> for Trouble {
    fn from(Shown(text): Shown) -> Self {
        Self {
            is_network: false,
            text,
        }
    }
}

enum Game {
    RuneLite { jar: Option<PathBuf> },
    Hdos,
    OldSchool,
    RuneScape(World),
}

impl Game {
    fn client(&self) -> Client {
        match self {
            Game::RuneLite { .. } => Client::RuneLite,
            Game::Hdos => Client::Hdos,
            Game::OldSchool => Client::OldSchool,
            Game::RuneScape(_) => Client::RuneScape,
        }
    }

    fn official(&self) -> Option<Official> {
        match self {
            Game::RuneLite { .. } | Game::Hdos => None,
            Game::OldSchool => Some(Official::OldSchool),
            Game::RuneScape(_) => Some(Official::Rs3),
        }
    }
}

/// The clients that Jagex makes.
#[derive(Clone, Copy)]
enum Official {
    Rs3,
    OldSchool,
}

impl Official {
    fn client(self) -> Client {
        match self {
            Official::Rs3 => Client::RuneScape,
            Official::OldSchool => Client::OldSchool,
        }
    }

    fn name(self) -> &'static str {
        self.client().name()
    }

    fn program(self) -> Program {
        match self {
            Official::Rs3 => Program {
                entry: RS3_ENTRY,
                download_size: RS3_DOWNLOAD_SIZE,
            },
            // Without a client there is no installer either.
            Official::OldSchool => platform::OLD_SCHOOL.unwrap_or(Program {
                entry: "osclient",
                download_size: "",
            }),
        }
    }
}

impl Worker {
    fn emit(&self, e: Event) {
        self.events.send(e);
    }

    /// Tells the window about a started game, and later that it ended.
    fn watch(&self, game: Running, log: Option<GameLog>, character: &Character, client: Client) {
        let id = self.games.get();
        self.games.set(id + 1);
        self.emit(Event::GameStarted {
            character_id: character.account_id.clone(),
            id,
            character: character.name().to_owned(),
            client: client.name(),
            front: game.front.clone(),
            stop: game.stop.clone(),
            log: log.as_ref().map(|log| log.file().to_owned()),
        });
        let events = self.events.clone();
        let playing = Playing::one_more(&self.playing);
        std::thread::spawn(move || {
            let ended = game.wait(|| {
                if let Some(log) = &log {
                    log.limit();
                }
            });
            if let Some(failure) = ended.failure.as_ref().filter(|_| !ended.stopped) {
                let what = format!("{} ended after {:?}", client.name(), ended.after);
                log::note(&what, &failure.status);
            }
            let end = |cause| how_it_ended(client, &ended, cause);
            let end = log.map_or_else(|| end(None), |log| log.finish(end));
            drop(playing);
            events.send(Event::GameClosed { id, end });
        });
    }

    fn accounts(&self) -> Accounts<'_> {
        Accounts {
            store: self.deps.store.as_ref(),
            api: self.deps.api.as_ref(),
            jwks: self.deps.jwks.as_ref(),
            renewing: &self.renewing,
        }
    }

    fn load(&self) -> Result<Settings, Shown> {
        Ok(Settings::load(&self.deps.settings_path)?)
    }

    fn save(&self, settings: &Settings) -> Result<(), Shown> {
        Ok(settings.save(&self.deps.settings_path)?)
    }

    fn publish(&self, settings: &Settings) {
        // Somebody may have thrown it away.
        let version =
            |which, version: &Option<String>| version.clone().filter(|_| self.is_installed(which));
        self.emit(Event::AccountsChanged(settings.accounts.clone()));
        self.emit(Event::SettingsChanged {
            runelite_app: settings.runelite_app.clone(),
            runelite_version: self.deps.launcher.runelite_version(),
            runelite_found: self
                .deps
                .launcher
                .find_runelite(settings.runelite_app.as_deref()),
            rs3_version: version(Official::Rs3, &settings.rs3_installed_version),
            old_school_version: version(
                Official::OldSchool,
                &settings.old_school_installed_version,
            ),
        });
    }

    fn startup(&self) {
        self.deps.launcher.clear_leftovers(&self.deps.home);
        let logs = self.deps.logs.clone();
        std::thread::spawn(move || logs.clean_left());
        match self.load() {
            Ok(s) => {
                self.publish(&s);
                // Those that were still in use when their account went. Without
                // the file, the user may have removed a damaged one, and is
                // about to add the accounts again.
                if self.deps.settings_path.exists() {
                    self.keep_copies(&s);
                }
            }
            Err(Shown(msg)) => self.emit(Event::Error(msg)),
        }
        self.emit(Event::Idle);
    }

    fn handle(&self, cmd: Command) {
        let result = match cmd {
            Command::AddAccount => self.sign_in(None),
            Command::ReSignIn { sub } => self.sign_in(Some(&sub)),
            Command::Remove { sub } => self.remove(&sub),
            Command::LaunchRuneLite {
                sub,
                character_id,
                jar,
                wrapper,
            } => self.launch(&sub, &character_id, Game::RuneLite { jar }, &wrapper),
            Command::LaunchRs3 {
                sub,
                character_id,
                world,
                wrapper,
            } => self.launch(&sub, &character_id, Game::RuneScape(world), &wrapper),
            Command::LaunchHdos {
                sub,
                character_id,
                wrapper,
            } => self.launch(&sub, &character_id, Game::Hdos, &wrapper),
            Command::LaunchOldSchool {
                sub,
                character_id,
                wrapper,
            } => self.launch(&sub, &character_id, Game::OldSchool, &wrapper),
            Command::ConfigureRuneLite => self.configure_runelite(),
            Command::UpdateRs3 => self.update(Official::Rs3, false).map(drop),
            Command::UpdateOldSchool => self.update(Official::OldSchool, false).map(drop),
            Command::SetRuneLiteApp { path } => self.set_runelite_app(path),
            Command::KeepReady(on) => {
                self.keeps_ready.set(on);
                self.deps.stopper.switch_off(false);
                self.look_at.set(i64::MIN);
                Ok(())
            }
            Command::GetReady(client) => {
                self.get_ready(client, true);
                Ok(())
            }
        };
        if let Err(Shown(msg)) = result {
            self.emit(Event::Error(msg));
        }
    }

    fn sign_in(&self, reauth_of: Option<&str>) -> Result<(), Shown> {
        // Read settings first: never run a sign-in we could not record.
        let mut settings = self.load()?;
        let expected = match reauth_of {
            Some(sub) => Some(nickname(&settings, sub)?),
            None => None,
        };
        self.deps.store.check()?;
        self.emit(Event::Busy("Connecting to Jagex…".into()));
        // Without internet the sign-in window would stay empty.
        self.deps.jwks.jwks(true)?;
        self.emit(Event::Busy(
            match &expected {
                Some(nick) => format!("Sign in as {nick} in the sign-in window…"),
                None => "Sign in to your Jagex account in the sign-in window…".into(),
            } + " Finish or close the sign-in window to continue.",
        ));
        let attempt = LoginAttempt::new();
        self.signing_in.store(true, Ordering::Relaxed);
        let resp = (self.deps.helper)(&attempt.request);
        // From here on Jagex gives a login, which must be saved before Lodestone
        // closes: nobody could end it later.
        let _saving = self.renewing.lock();
        self.signing_in.store(false, Ordering::Relaxed);
        let new = match attempt.finish(
            resp,
            self.deps.api.as_ref(),
            self.deps.jwks.as_ref(),
            (self.deps.now)(),
        ) {
            Ok(n) => n,
            Err(AuthError::Cancelled) => {
                self.emit(Event::Info("Sign-in cancelled".into()));
                return Ok(());
            }
            Err(AuthError::Helper(reason)) => {
                log::note("signing in", &reason);
                return Err(LOGIN_START_MESSAGE.into());
            }
            Err(e @ AuthError::BlockedHost(_)) => {
                log::note("signing in", &e);
                return Err(e.to_string().into());
            }
            Err(e) => return Err(e.into()),
        };
        if let (Some(sub), Some(nick)) = (reauth_of, &expected)
            && new.sub != sub
        {
            // The tokens belong to an account we will not keep: give them back.
            if let Some(rt) = &new.refresh_token {
                let _ = self.deps.api.revoke(rt);
            }
            return Err(format!(
                "That was a different Jagex account. Sign in as {nick} to fix this account."
            )
            .into());
        }
        let (nick, sub) = (new.nickname.clone(), new.sub.clone());
        let is_new = !settings.accounts.iter().any(|a| a.sub == sub);
        self.accounts().add(&mut settings, new)?;
        if let Err(unsaved) = self.save(&settings) {
            // An account that isn't in the list could never be removed.
            if is_new {
                let _ = self.accounts().remove(&mut settings, &sub);
            }
            return Err(unsaved);
        }
        self.publish(&settings);
        self.emit(Event::Info(format!("Signed in as {nick}")));
        Ok(())
    }

    fn remove(&self, sub: &str) -> Result<(), Shown> {
        let mut settings = self.load()?;
        let nick = nickname(&settings, sub)?;
        self.emit(Event::Busy(format!("Removing {nick}…")));
        let has_ended = self.accounts().remove(&mut settings, sub)?;
        self.save(&settings)?;
        // Choices that were kept apart (preferences.rs) have its ids in them.
        let damaged = self.deps.settings_path.with_file_name("window.json.bad");
        let _ = crate::files::remove(&damaged);
        self.publish(&settings);
        self.emit(if has_ended {
            Event::Info(format!("Removed {nick}"))
        } else {
            // That one stays until the user has read it.
            Event::Error(format!(
                "Removed {nick}. Its login couldn’t be ended at Jagex, so it may still work for some time."
            ))
        });
        self.keep_copies(&settings);
        Ok(())
    }

    fn keep_copies(&self, settings: &Settings) {
        let characters = settings.accounts.iter().flat_map(|a| &a.characters);
        let ids: Vec<_> = characters.map(|c| c.account_id.clone()).collect();
        self.deps.launcher.keep_copies_of(&ids);
        self.deps.logs.keep_only(&ids);
    }

    /// Shows how it goes while RuneLite is made ready. `busy` is what to say
    /// again after a note.
    fn tell(&self, step: Step, what: &str, busy: &str) {
        match step {
            Step::Downloading { bytes } => {
                let size = bytes.div_ceil(1_000_000);
                self.emit(Event::Busy(format!("Downloading {what} (~{size} MB)…")));
            }
            Step::Progress(p) => self.emit(Event::Progress(p)),
            Step::Waiting(text) => self.emit(Event::Busy(text.to_owned())),
            Step::Note(text) => {
                self.emit(Event::Info(text));
                self.emit(Event::Busy(busy.to_owned()));
            }
        }
    }

    fn configure_runelite(&self) -> Result<(), Shown> {
        let settings = self.load()?;
        let opening = "Opening RuneLite’s options…".to_owned();
        self.emit(Event::Busy(opening.clone()));
        let launcher = &self.deps.launcher;
        let before = launcher.runelite_version();
        let result = launcher.configure_runelite(
            settings.runelite_app.as_deref(),
            &self.deps.home,
            &|step| self.tell(step, RUNELITE, &opening),
        );
        if launcher.runelite_version() != before {
            self.publish(&settings);
        }
        result.map_err(|e| {
            log_launch(&e);
            Shown(launch_message(&e))
        })?;
        self.emit(Event::Info(
            "RuneLite’s options open in their own window. Changes count from the next start."
                .into(),
        ));
        Ok(())
    }

    fn launch(
        &self,
        sub: &str,
        character_id: &str,
        game: Game,
        wrapper: &Wrapper,
    ) -> Result<(), Shown> {
        let mut settings = self.load()?;
        let nick = nickname(&settings, sub)?;
        self.emit(Event::Busy(format!("Checking {nick}’s session…")));
        let before = settings.accounts.clone();
        let status = self
            .accounts()
            .ensure_session(&mut settings, sub, (self.deps.now)());
        // `ensure_session` may have refreshed characters or flagged the
        // account even when it then fails, so also persist and publish then.
        // A game can start without that, such as on a full disk.
        let unsaved = if settings.accounts == before {
            None
        } else {
            self.save(&settings).err().map(|Shown(text)| text)
        };
        self.emit(Event::AccountsChanged(settings.accounts.clone()));
        let (session_id, characters) = match status? {
            SessionStatus::Ready {
                session_id,
                characters,
            } => (session_id, characters),
            SessionStatus::NeedsSignIn => {
                return Err(format!("{nick} needs to sign in again").into());
            }
            SessionStatus::Offline => {
                return Err(UNREACHABLE.to_owned().into());
            }
        };
        let character = characters
            .into_iter()
            .find(|c| c.account_id == character_id)
            .ok_or_else(|| Shown("That character is no longer on this account".into()))?;
        let id = LaunchIdentity {
            session_id,
            character_id: character.account_id.clone(),
            display_name: character.display_name.clone(),
        };
        let name = character.name();
        let note = RefCell::new(unsaved);
        let client = game.client();
        if let Some(which) = game.official()
            && let Some(text) = self.update(which, true)?
        {
            note.replace(Some(text));
        }
        let log = self.deps.logs.begin(client, &id, name);
        // A game starts without a log too.
        let log = log
            .map_err(|e| log::note("making a log for a game", &e))
            .ok();
        let way = Way {
            wrapper,
            log: log.as_ref(),
            world: match game {
                Game::RuneScape(world) => world,
                _ => World::Live,
            },
        };
        let launched = match &game {
            Game::RuneLite { jar } => {
                let starting = format!("Starting RuneLite as {name}…");
                self.emit(Event::Busy(starting.clone()));
                let before = self.deps.launcher.runelite_version();
                let which = RuneLite {
                    app: settings.runelite_app.as_deref(),
                    jar: jar.as_deref(),
                    home: &self.deps.home,
                    way,
                };
                let is_as_usual = Cell::new(jar.is_none() && settings.runelite_app.is_none());
                let result = self.deps.launcher.runelite(which, &id, &|step| {
                    if let Step::Note(text) = &step {
                        is_as_usual.set(false);
                        note.replace(Some(text.clone()));
                    }
                    self.tell(step, RUNELITE, &starting);
                });
                let new = self.deps.launcher.runelite_version() != before;
                if new {
                    self.publish(&settings);
                }
                // It only looks once a day, which isn't what the user asked for.
                let is_newest = new || !self.owed.borrow().contains(&client);
                if result.is_ok() && is_as_usual.get() && is_newest {
                    self.is_newest(client, new);
                }
                result
            }
            Game::Hdos => {
                let starting = format!("Starting HDOS as {name}…");
                self.emit(Event::Busy(starting.clone()));
                let home = &self.deps.home;
                self.deps.launcher.hdos(home, &id, way, &|step| {
                    if let Step::Note(text) = &step {
                        note.replace(Some(text.clone()));
                    }
                    self.tell(step, "HDOS", &starting);
                })
            }
            Game::OldSchool | Game::RuneScape(_) => {
                self.emit(Event::Busy(format!(
                    "Starting {} as {name}…",
                    client.name()
                )));
                let app = |which: Official| self.install_dir(which).join(which.program().entry);
                match game {
                    Game::OldSchool => {
                        let app = app(Official::OldSchool);
                        self.deps.launcher.old_school(&app, &id, way)
                    }
                    _ => self.deps.launcher.rs3(&app(Official::Rs3), &id, way),
                }
            }
        };
        let running = launched.map_err(|e| {
            if let Some(log) = &log {
                log.discard();
            }
            log_launch(&e);
            match (&e, wrapper.program()) {
                (LaunchError::Spawn(_), Some(program)) => Shown(format!(
                    "Couldn’t start “{program}” — check the launch command in Settings"
                )),
                _ => Shown(launch_message(&e)),
            }
        })?;
        self.watch(running, log, &character, client);
        // Repeated here, or it would be gone before anyone could read it.
        let note = note
            .into_inner()
            .map_or(String::new(), |n| format!(". {n}"));
        self.emit(Event::Info(format!("Launched {name}{note}")));
        Ok(())
    }

    fn install_dir(&self, which: Official) -> PathBuf {
        match which {
            Official::Rs3 => self.deps.rs3_dir.clone(),
            Official::OldSchool => self.deps.rs3_dir.join("oldschool"),
        }
    }

    /// Installs or updates one of Jagex's clients if needed and records what is installed.
    ///
    /// With `use_installed_on_failure` (launching), any update failure is not
    /// fatal when a copy is already installed: the launch goes on with it, and
    /// the launcher verifies it before starting. That includes a downloaded
    /// candidate failing verification, since a refused candidate is never
    /// installed. Only a missing installed copy makes the failure an error.
    /// Returns what the user should know about such a failure.
    fn update(
        &self,
        which: Official,
        use_installed_on_failure: bool,
    ) -> Result<Option<String>, Shown> {
        let (name, program, dir) = (which.name(), which.program(), self.install_dir(which));
        let mut settings = self.load()?;
        let installed = dir.join(program.entry);
        let first_time = !installed.exists();
        self.emit(Event::Busy(if first_time {
            format!(
                "Downloading {name} (first time, {})…",
                program.download_size
            )
        } else {
            format!("Checking for {name} updates…")
        }));
        let events = self.events.clone();
        let progress = move |p: f32| {
            events.send(Event::Progress(p));
        };
        let outcome = match self.newest(which, &settings, &progress)? {
            Ok(outcome) => outcome,
            Err(e) if use_installed_on_failure && installed.exists() => {
                let note = format!(
                    "Couldn't update {name} ({}); using the installed version",
                    install_reason(&e)
                );
                self.emit(Event::Info(note.clone()));
                return Ok(Some(note));
            }
            Err(e) => return Err(Shown(install_message(name, &e))),
        };
        let new = matches!(outcome, InstallOutcome::Installed { .. });
        if let InstallOutcome::Installed { id, version } = outcome {
            match self.record(which, &mut settings, id, &version) {
                // The game itself is there, so it can start.
                Err(Shown(text)) if use_installed_on_failure => return Ok(Some(text)),
                saved => saved?,
            }
            self.emit(Event::Info(format!("{name} updated to {version}")));
        } else {
            self.emit(Event::Info(format!("{name} is up to date")));
        }
        self.is_newest(which.client(), new);
        Ok(None)
    }

    /// The outer error is for a system that the client isn't made for.
    fn newest(
        &self,
        which: Official,
        settings: &Settings,
        progress: &dyn Fn(f32),
    ) -> Result<Result<InstallOutcome, Rs3Error>, Shown> {
        let (installer, known) = match which {
            Official::Rs3 => (self.deps.rs3.as_ref(), &settings.rs3_installed_id),
            Official::OldSchool => (
                self.deps.old_school.as_deref().ok_or_else(|| {
                    Shown("Jagex has no Old School client for this system — use RuneLite".into())
                })?,
                &settings.old_school_installed_id,
            ),
        };
        let result = installer.ensure(&self.install_dir(which), known.as_deref(), progress);
        if let Err(e) = &result
            && self.deps.stopper.asked().is_none()
        {
            let what = format!("updating {}", which.name());
            match e {
                // The rest of its text names a folder of the user's.
                Rs3Error::Verify(VerifyError::BadSignature { detail, .. }) => {
                    log::note(&what, &format_args!("bad signature: {detail}"));
                }
                _ => log::note(&what, e),
            }
        }
        Ok(result)
    }

    /// What is installed now.
    fn record(
        &self,
        which: Official,
        settings: &mut Settings,
        id: String,
        version: &str,
    ) -> Result<(), Shown> {
        let (known, shown) = match which {
            Official::Rs3 => (
                &mut settings.rs3_installed_id,
                &mut settings.rs3_installed_version,
            ),
            Official::OldSchool => (
                &mut settings.old_school_installed_id,
                &mut settings.old_school_installed_version,
            ),
        };
        *known = Some(id);
        *shown = Some(version.to_owned());
        let saved = self.save(settings);
        self.publish(settings);
        saved
    }

    // ---- Updates ahead of time ----

    /// Whether it is time to look for updates, if nothing happens.
    fn is_due(&self) -> bool {
        let is_playing = self.playing.load(Ordering::Relaxed) > 0;
        let now = (self.deps.now)();
        // A clock that was set back must not postpone it for long.
        let (at, latest) = (self.look_at.get(), now.saturating_add(LOOK_AGAIN));
        let is_time = now >= at || at > latest;
        // Else the next command is on its way.
        let is_free = !is_playing && !self.deps.stopper.is_awaited();
        self.keeps_ready.get() && is_free && is_time
    }

    /// How long to wait for a command.
    fn sleeps(&self) -> Duration {
        let quiet = self.deps.quiet;
        if self.is_due() { quiet } else { quiet * ASLEEP }
    }

    fn get_ready_by_itself(&self) {
        if self.is_due() {
            self.get_ready(None, false);
        }
    }

    /// Gets the newest of `only`, or of every client that is there. Stops as
    /// soon as the user wants something else.
    fn get_ready(&self, only: Option<Client>, at_once: bool) {
        let clients = match only {
            Some(client) => vec![client],
            None => Client::ALL
                .into_iter()
                .filter(|c| self.is_there(*c))
                .collect(),
        };
        let stopper = &self.deps.stopper;
        let now = (self.deps.now)();
        let mut next = LOOK_AGAIN;
        let mut is_stopped = false;
        for client in clients {
            let tell = |state| self.emit(Event::Ahead { client, state });
            if at_once {
                self.not_before.borrow_mut().remove(&client);
                self.owed.borrow_mut().insert(client);
            } else if self.must_wait(client, now) {
                continue;
            }
            let at_once = self.owed.borrow().contains(&client);
            // Also for this one: the command looks for it itself.
            if stopper.is_awaited() {
                is_stopped = true;
                tell(ahead::State::Later);
                continue;
            }
            stopper.begin(client);
            tell(ahead::State::Checking);
            let has_begun = Cell::new(false);
            let progress = |part| {
                has_begun.set(true);
                tell(ahead::State::Downloading(part));
            };
            // The same as for a command.
            let result = catch_unwind(AssertUnwindSafe(|| {
                self.get_newest(client, at_once, &progress)
            }));
            let asked = stopper.asked();
            stopper.end();
            if let (Some(_), Ok(Err(trouble)), None) = (only, &result, asked) {
                // The user waits for this one.
                self.emit(Event::Error(trouble.text.clone()));
            }
            let new = has_begun.get();
            tell(match (result, asked) {
                (Ok(Ok(())), _) => {
                    self.owed.borrow_mut().remove(&client);
                    ahead::State::Newest { new }
                }
                (_, Some(Why::Pause)) => {
                    self.not_before.borrow_mut().insert(client, i64::MAX);
                    ahead::State::Paused
                }
                (_, Some(Why::MakeRoom)) => {
                    is_stopped = true;
                    ahead::State::Later
                }
                (result, None) => {
                    let is_network = matches!(
                        result,
                        Ok(Err(Trouble {
                            is_network: true,
                            ..
                        }))
                    );
                    if is_network && !new {
                        next = next.min(TRY_AGAIN);
                    } else if new && !is_network {
                        // It would download all of it again for nothing.
                        self.not_before.borrow_mut().insert(client, now + DAY);
                    }
                    ahead::State::Failed
                }
            });
        }
        if is_stopped {
            // As soon as it is quiet again.
            self.look_at.set(now);
        } else if only.is_none() {
            self.look_at.set(now + next);
        }
    }

    fn must_wait(&self, client: Client, now: i64) -> bool {
        let until = self.not_before.borrow().get(&client).copied();
        // A clock that was set back must not postpone it for long.
        until.is_some_and(|at| at > now && (at == i64::MAX || at - now <= DAY))
    }

    /// The command of the user got the newest itself.
    fn is_newest(&self, client: Client, new: bool) {
        self.not_before.borrow_mut().remove(&client);
        self.owed.borrow_mut().remove(&client);
        let state = ahead::State::Newest { new };
        self.emit(Event::Ahead { client, state });
    }

    fn is_installed(&self, which: Official) -> bool {
        self.install_dir(which).join(which.program().entry).exists()
    }

    /// HDOS gets its updates itself.
    fn is_there(&self, client: Client) -> bool {
        match client {
            Client::RuneLite => {
                let has_own = self.load().is_ok_and(|s| s.runelite_app.is_some());
                !has_own && self.deps.launcher.runelite_version().is_some()
            }
            Client::Hdos => false,
            Client::OldSchool => {
                self.deps.old_school.is_some() && self.is_installed(Official::OldSchool)
            }
            Client::RuneScape => self.is_installed(Official::Rs3),
        }
    }

    /// What went wrong is in Lodestone's log: nobody waits for this.
    fn get_newest(
        &self,
        client: Client,
        at_once: bool,
        progress: &dyn Fn(f32),
    ) -> Result<(), Trouble> {
        let which = match client {
            Client::Hdos => return Err(Shown::from("HDOS gets its updates itself").into()),
            Client::RuneScape => Official::Rs3,
            Client::OldSchool => Official::OldSchool,
            Client::RuneLite => {
                let launcher = &self.deps.launcher;
                let before = launcher.runelite_version();
                let result = launcher.update_runelite(at_once, &|step| match step {
                    Step::Downloading { .. } => progress(0.0),
                    Step::Progress(part) => progress(part),
                    Step::Waiting(_) | Step::Note(_) => {}
                });
                if launcher.runelite_version() != before
                    && let Ok(settings) = self.load()
                {
                    self.publish(&settings);
                }
                return result.map_err(|e| {
                    if self.deps.stopper.asked().is_none() {
                        log_launch(&e);
                    }
                    let is_network = matches!(
                        e,
                        LaunchError::RuneLite(RuneLiteError::Download(
                            DownloadError::Http(_) | DownloadError::NotFound(_),
                        ))
                    );
                    let text = launch_message(&e);
                    Trouble { is_network, text }
                });
            }
        };
        let mut settings = self.load()?;
        match self.newest(which, &settings, progress)? {
            Ok(InstallOutcome::Installed { id, version }) => {
                Ok(self.record(which, &mut settings, id, &version)?)
            }
            Ok(InstallOutcome::UpToDate) => Ok(()),
            Err(e) => Err(Trouble {
                is_network: matches!(e, Rs3Error::Http(_)),
                text: install_message(which.name(), &e),
            }),
        }
    }

    fn set_runelite_app(&self, path: Option<PathBuf>) -> Result<(), Shown> {
        let mut settings = self.load()?;
        settings.runelite_app = path;
        self.save(&settings)?;
        self.publish(&settings);
        self.emit(Event::Info("RuneLite location saved".into()));
        Ok(())
    }
}

fn nickname(settings: &Settings, sub: &str) -> Result<String, Shown> {
    settings
        .accounts
        .iter()
        .find(|a| a.sub == sub)
        .map(|a| a.nickname.clone())
        .ok_or_else(|| AccountError::NotFound.into())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicI64;
    use std::time::Duration;

    use jsonwebtoken::Algorithm::RS256;
    use serde_json::json;
    use url::Url;

    use std::path::Path;

    use super::*;
    use crate::auth::api::{Character, TokenSet};
    use crate::auth::consts::{CONSENT_CLIENT_ID, LAUNCHER_CLIENT_ID, LAUNCHER_REDIRECT};
    use crate::auth::test_support::{FakeApi, StaticJwks, sign};
    use crate::clients::launch::Failure;
    use crate::clients::rs3::install::{Fetch, FetchInstaller, Layout, Part};
    use crate::secret::Secret;
    use crate::store::{AccountSecrets, MemoryStore};

    const NOW: i64 = 1500;

    fn token(sub: &str, aud: &str, nonce: Option<&str>) -> String {
        let mut c = json!({"sub":sub,"nickname":"Main","aud":aud,
                           "iss":"https://account.jagex.com/","exp":2000,"iat":1000});
        if let Some(n) = nonce {
            c["nonce"] = json!(n);
        }
        sign(c, "test-1", RS256)
    }

    fn query(url: &str, key: &str) -> String {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .unwrap()
    }

    /// What the helper would capture for `sub` signing in through `req`.
    fn captured(req: &HelperRequest, sub: &str) -> HelperResponse {
        let state1 = query(&req.launcher_auth_url, "state");
        let state2 = query(&req.consent_auth_url, "state");
        let nonce = query(&req.consent_auth_url, "nonce");
        let id = token(sub, CONSENT_CLIENT_ID, Some(&nonce));
        HelperResponse::Captured {
            launcher_callback: Secret::new(format!(
                "{LAUNCHER_REDIRECT}?code=SEKRIT-code&state={state1}"
            )),
            consent_callback: Secret::new(format!("http://localhost#id_token={id}&state={state2}")),
        }
    }

    struct FailFetch;
    impl Fetch for FailFetch {
        fn get(&self, _: &Url, _: &dyn Fn()) -> Result<Vec<u8>, Rs3Error> {
            Err(Rs3Error::Http("no network in tests".into()))
        }
    }

    /// Reports a fresh install without touching the network or disk.
    struct InstallsVersion;
    impl Rs3Installer for InstallsVersion {
        fn ensure(
            &self,
            dir: &Path,
            installed_id: Option<&str>,
            progress: &dyn Fn(f32),
        ) -> Result<InstallOutcome, Rs3Error> {
            assert_eq!(installed_id, None);
            progress(0.5);
            std::fs::create_dir_all(dir.join(RS3_ENTRY).parent().unwrap())?;
            std::fs::write(dir.join(RS3_ENTRY), "x")?;
            Ok(InstallOutcome::Installed {
                id: "ab12".into(),
                version: "9.9".into(),
            })
        }
    }

    type Extra = (Option<String>, Option<PathBuf>);

    /// Records launches instead of starting anything.
    #[derive(Clone, Default)]
    struct FakeLauncher {
        launched: Arc<Mutex<Vec<(String, String)>>>,
        /// The program around the game, and the user's own jar.
        extras: Arc<Mutex<Vec<Extra>>>,
        cannot_start: bool,
        /// Dropping one ends that game.
        running: Arc<Mutex<Vec<Sender<Ended>>>>,
        kept: Arc<Mutex<Vec<String>>>,
        steps: Vec<Step>,
        refuse: bool,
        panic: bool,
        /// Of RuneLite, when it is there.
        version: Option<String>,
        /// Whether each look for a newer RuneLite had to be at once.
        looks: Arc<Mutex<Vec<bool>>>,
        worlds: Arc<Mutex<Vec<World>>>,
    }

    impl FakeLauncher {
        fn record(&self, game: &str, id: &LaunchIdentity) -> Result<Running, LaunchError> {
            assert!(!self.panic, "launcher blew up");
            if self.refuse {
                return Err(LaunchError::Verify(VerifyError::ConfigUnreadable(
                    "test".into(),
                )));
            }
            self.launched
                .lock()
                .unwrap()
                .push((game.into(), id.session_id.expose().to_owned()));
            if self.cannot_start {
                return Err(LaunchError::Spawn("entity not found".into()));
            }
            let (end, running) = Running::fake();
            self.running.lock().unwrap().push(end);
            Ok(running)
        }
    }

    impl Launcher for FakeLauncher {
        fn runelite(
            &self,
            which: RuneLite,
            id: &LaunchIdentity,
            tell: &dyn Fn(Step),
        ) -> Result<Running, LaunchError> {
            assert!(which.home.ends_with("home"));
            self.extras.lock().unwrap().push((
                which.way.wrapper.program().map(str::to_owned),
                which.jar.map(Path::to_owned),
            ));
            for step in &self.steps {
                tell(step.clone());
            }
            self.record("runelite", id)
        }
        fn configure_runelite(
            &self,
            _app: Option<&Path>,
            home: &Path,
            _tell: &dyn Fn(Step),
        ) -> Result<(), LaunchError> {
            let home = home.display().to_string();
            self.launched
                .lock()
                .unwrap()
                .push(("configure".into(), home));
            Ok(())
        }
        fn rs3(&self, _app: &Path, id: &LaunchIdentity, way: Way) -> Result<Running, LaunchError> {
            let program = way.wrapper.program().map(str::to_owned);
            self.extras.lock().unwrap().push((program, None));
            self.worlds.lock().unwrap().push(way.world);
            self.record("rs3", id)
        }
        fn hdos(
            &self,
            home: &Path,
            id: &LaunchIdentity,
            _way: Way,
            tell: &dyn Fn(Step),
        ) -> Result<Running, LaunchError> {
            for step in &self.steps {
                tell(step.clone());
            }
            let home = home.file_name().unwrap().to_string_lossy();
            self.record(&format!("hdos in {home}"), id)
        }
        fn old_school(
            &self,
            app: &Path,
            id: &LaunchIdentity,
            way: Way,
        ) -> Result<Running, LaunchError> {
            assert!(app.parent().unwrap().ends_with("rs3/oldschool"));
            let program = way.wrapper.program().map(str::to_owned);
            self.extras.lock().unwrap().push((program, None));
            self.record("old school", id)
        }
        fn update_runelite(&self, at_once: bool, tell: &dyn Fn(Step)) -> Result<(), LaunchError> {
            assert!(!self.panic, "launcher blew up");
            self.looks.lock().unwrap().push(at_once);
            for step in &self.steps {
                tell(step.clone());
            }
            Ok(())
        }
        fn runelite_version(&self) -> Option<String> {
            self.version.clone()
        }
        fn keep_copies_of(&self, character_ids: &[String]) {
            *self.kept.lock().unwrap() = character_ids.to_vec();
        }
        /// Pretends an explicit choice is valid and nothing is auto-detected.
        fn find_runelite(&self, app: Option<&Path>) -> Option<PathBuf> {
            app.map(Path::to_path_buf)
        }
    }

    /// Lets a test inspect the `FakeApi` after handing it to the worker.
    struct SharedApi(Arc<FakeApi>);

    impl AuthApi for SharedApi {
        fn exchange_code(&self, c: &Secret, v: &Secret) -> Result<TokenSet, AuthError> {
            self.0.exchange_code(c, v)
        }
        fn refresh(&self, t: &Secret) -> Result<TokenSet, AuthError> {
            self.0.refresh(t)
        }
        fn revoke(&self, t: &Secret) -> Result<(), AuthError> {
            self.0.revoke(t)
        }
        fn create_session(&self, t: &Secret) -> Result<Secret, AuthError> {
            self.0.create_session(t)
        }
        fn list_characters(&self, s: &Secret) -> Result<Vec<Character>, AuthError> {
            self.0.list_characters(s)
        }
    }

    struct Harness {
        api: Arc<FakeApi>,
        tx: Sender<Command>,
        rx: Receiver<Event>,
        finish: Finish,
        settings_path: PathBuf,
        _dir: tempfile::TempDir,
    }

    impl Harness {
        /// Sends `cmd` and returns every event up to and including `Idle`.
        fn run(&self, cmd: Command) -> Vec<Event> {
            self.tx.send(cmd).unwrap();
            self.until_idle()
        }

        fn until_idle(&self) -> Vec<Event> {
            let mut out = vec![];
            loop {
                let e = self.rx.recv_timeout(Duration::from_secs(10)).unwrap();
                let done = e == Event::Idle;
                out.push(e);
                if done {
                    return out;
                }
            }
        }

        fn settings(&self) -> Settings {
            Settings::load(&self.settings_path).unwrap()
        }
    }

    struct Setup {
        api: FakeApi,
        store: Box<dyn SecretStore>,
        launcher: FakeLauncher,
        rs3: Box<dyn Rs3Installer>,
        old_school: Option<Box<dyn Rs3Installer>>,
        helper: HelperFn,
        jwks: Box<dyn JwksSource + Send>,
        accounts: Vec<AccountEntry>,
        logs: Option<Logs>,
        stopper: Stopper,
        keep_ready: bool,
        clock: Arc<AtomicI64>,
        /// Clients of Jagex that are there already.
        installed: Vec<&'static str>,
        has_settings: bool,
    }

    /// Neither the keys nor anything else can be read.
    struct NoInternet;

    impl JwksSource for NoInternet {
        fn jwks(&self, _: bool) -> Result<jsonwebtoken::jwk::JwkSet, AuthError> {
            Err(AuthError::Offline)
        }
    }

    impl Setup {
        fn new() -> Self {
            let mut api = FakeApi::new(Some(token("u1", LAUNCHER_CLIENT_ID, None)));
            api.refresh_token = Some("SEKRIT-refresh".into());
            Self {
                api,
                store: Box::new(MemoryStore::new()),
                launcher: FakeLauncher::default(),
                rs3: Box::new(FetchInstaller {
                    fetch: FailFetch,
                    layout: Layout {
                        parts: &[Part {
                            name: RS3_ENTRY,
                            verify: |_| Ok(()),
                        }],
                        manifest_url: "https://example.com/list.json",
                    },
                }),
                old_school: None,
                helper: Box::new(|req| captured(req, "u1")),
                jwks: Box::new(StaticJwks::fixture()),
                accounts: vec![],
                logs: None,
                stopper: Stopper::default(),
                keep_ready: false,
                clock: Arc::new(NOW.into()),
                installed: vec![],
                has_settings: true,
            }
        }

        /// An existing account `u1` whose stored session is `session`.
        fn with_account(mut self, session: &str) -> Self {
            self.store
                .save(
                    "u1",
                    &AccountSecrets {
                        refresh_token: Some(Secret::new("SEKRIT-refresh")),
                        session_id: Secret::new(session),
                    },
                )
                .unwrap();
            self.accounts.push(AccountEntry {
                sub: "u1".into(),
                nickname: "Main".into(),
                characters: vec![Character {
                    account_id: "a1".into(),
                    display_name: "Zezima".into(),
                }],
                needs_sign_in: false,
            });
            self
        }

        fn start(self) -> Harness {
            let dir = tempfile::tempdir().unwrap();
            let settings_path = dir.path().join("settings.json");
            let home = dir.path().join("home");
            std::fs::create_dir(&home).unwrap();
            let settings = Settings {
                accounts: self.accounts,
                ..Default::default()
            };
            if self.has_settings {
                settings.save(&settings_path).unwrap();
            }
            for program in self.installed {
                let program = dir.path().join("rs3").join(program);
                std::fs::create_dir_all(program.parent().unwrap()).unwrap();
                std::fs::write(program, "x").unwrap();
            }
            let api = Arc::new(self.api);
            let (tx, rx, finish) = spawn(
                Deps {
                    store: self.store,
                    api: Box::new(SharedApi(api.clone())),
                    jwks: self.jwks,
                    rs3: self.rs3,
                    old_school: self.old_school,
                    launcher: Box::new(self.launcher),
                    helper: self.helper,
                    settings_path: settings_path.clone(),
                    rs3_dir: dir.path().join("rs3"),
                    logs: self
                        .logs
                        .unwrap_or_else(|| Logs::new(dir.path().join("logs"), &home)),
                    home,
                    now: Box::new(move || self.clock.load(Ordering::Relaxed)),
                    stopper: self.stopper,
                    keep_ready: self.keep_ready,
                    quiet: Duration::from_millis(5),
                },
                || {},
            );
            let h = Harness {
                api,
                tx,
                rx,
                finish,
                settings_path,
                _dir: dir,
            };
            h.until_idle();
            h
        }
    }

    fn launch_rl() -> Command {
        Command::LaunchRuneLite {
            sub: "u1".into(),
            character_id: "a1".into(),
            jar: None,
            wrapper: Wrapper::default(),
        }
    }

    fn errors(events: &[Event]) -> Vec<&str> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Error(m) => Some(m.as_str()),
                _ => None,
            })
            .collect()
    }

    fn last_accounts(events: &[Event]) -> Option<&Vec<AccountEntry>> {
        events.iter().rev().find_map(|e| match e {
            Event::AccountsChanged(a) => Some(a),
            _ => None,
        })
    }

    #[test]
    fn startup_publishes_accounts() {
        let s = Setup::new().with_account("x");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        Settings {
            accounts: s.accounts.clone(),
            ..Default::default()
        }
        .save(&path)
        .unwrap();
        let (_tx, rx, _) = spawn(
            Deps {
                store: s.store,
                api: Box::new(s.api),
                jwks: Box::new(StaticJwks::fixture()),
                rs3: s.rs3,
                old_school: None,
                launcher: Box::new(s.launcher),
                helper: s.helper,
                settings_path: path,
                rs3_dir: dir.path().into(),
                logs: Logs::new(dir.path().join("logs"), dir.path()),
                home: dir.path().join("home"),
                now: Box::new(|| NOW),
                stopper: Stopper::default(),
                keep_ready: false,
                quiet: Duration::from_secs(1),
            },
            || {},
        );
        let first = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(first, Event::AccountsChanged(a) if a.len() == 1));
    }

    #[test]
    fn add_account_emits_accounts_changed() {
        let h = Setup::new().start();
        let events = h.run(Command::AddAccount);
        assert!(errors(&events).is_empty(), "{events:?}");
        assert_eq!(last_accounts(&events).unwrap().len(), 1);
        assert!(events.contains(&Event::Info("Signed in as Main".into())));
        assert_eq!(h.settings().accounts[0].sub, "u1");
        assert_eq!(events.last(), Some(&Event::Idle));
    }

    /// Makes every save of the settings fail from now on.
    fn block_settings(h: &Harness) {
        std::fs::create_dir(h._dir.path().join("settings.json.tmp")).unwrap();
    }

    #[test]
    fn an_account_that_cannot_be_listed_is_signed_out_again() {
        let h = Setup::new().start();
        block_settings(&h);
        let events = h.run(Command::AddAccount);
        assert_eq!(errors(&events).len(), 1, "{events:?}");
        assert_eq!(h.api.revoked(), ["SEKRIT-refresh"]);
        assert!(h.settings().accounts.is_empty());

        // One that is listed keeps its new login.
        let mut s = Setup::new().with_account("dead-session");
        s.accounts[0].needs_sign_in = true;
        let h = s.start();
        block_settings(&h);
        let events = h.run(Command::ReSignIn { sub: "u1".into() });
        assert_eq!(errors(&events).len(), 1, "{events:?}");
        assert!(h.api.revoked().is_empty());
    }

    #[test]
    fn an_updated_game_starts_also_when_that_cannot_be_recorded() {
        let mut s = Setup::new().with_account("session-1");
        s.rs3 = Box::new(InstallsVersion);
        // As the server gives them, so nothing else needs saving.
        s.accounts[0].characters = s.api.characters.clone();
        let launcher = s.launcher.clone();
        let h = s.start();
        block_settings(&h);
        let events = h.run(Command::LaunchRs3 {
            sub: "u1".into(),
            character_id: "a1".into(),
            world: World::Live,
            wrapper: Wrapper::default(),
        });
        assert!(errors(&events).is_empty(), "{events:?}");
        assert_eq!(launcher.launched.lock().unwrap().len(), 1);
        // Asked for on its own, it is an error.
        assert_eq!(errors(&h.run(Command::UpdateRs3)).len(), 1);
    }

    #[test]
    fn without_internet_no_empty_sign_in_window_opens() {
        let mut s = Setup::new();
        s.jwks = Box::new(NoInternet);
        let opened = Arc::new(AtomicBool::new(false));
        let seen = opened.clone();
        s.helper = Box::new(move |_| {
            seen.store(true, Ordering::Relaxed);
            HelperResponse::Cancelled
        });
        let events = s.start().run(Command::AddAccount);
        assert_eq!(errors(&events), [UNREACHABLE]);
        assert!(!opened.load(Ordering::Relaxed));
    }

    #[test]
    fn trouble_at_jagex_says_what_to_do() {
        // While signing in.
        for status in [403, 429, 503] {
            let mut s = Setup::new();
            s.api.create_session_status = Some(status);
            let events = s.start().run(Command::AddAccount);
            assert_eq!(errors(&events), [UNREACHABLE], "{status}");
        }
        // While starting a game.
        let mut s = Setup::new().with_account("old");
        s.api.stale_list_status = Some(404);
        assert_eq!(errors(&s.start().run(launch_rl())), [UNREACHABLE]);
    }

    #[test]
    fn a_download_that_is_gone_is_not_called_unsafe() {
        let gone = || DownloadError::NotFound("https://example.com/a".into());
        let runelite = runelite_message(&RuneLiteError::Download(gone()));
        assert_eq!(
            runelite,
            "Couldn't download RuneLite — check your connection or try again later"
        );
        for e in [
            HdosError::Download(gone()),
            HdosError::Java(RuneLiteError::Download(gone())),
        ] {
            assert_eq!(
                hdos_message(&e),
                "Couldn't download HDOS — update Lodestone, or try again later"
            );
        }
    }

    #[test]
    fn the_log_has_the_cause_of_a_refused_start_without_folders() {
        let refused = VerifyError::BadSignature {
            app: "/Users/somebody/RuneLite.app".into(),
            detail: "a sealed resource is missing".into(),
        };
        let full = std::io::Error::from(ErrorKind::StorageFull);
        for (e, cause) in [
            (LaunchError::Verify(refused), "a sealed resource is missing"),
            (
                RuneLiteError::WrongChecksum("RuneLite.jar").into(),
                "RuneLite.jar doesn't match its published checksum",
            ),
            (LaunchError::Copy(full), "no storage space"),
            (
                RuneLiteError::NoChecksum("Java").into(),
                "Java was published without a checksum",
            ),
            (
                RuneLiteError::Malformed("Java").into(),
                "unexpected release data for Java",
            ),
            (
                RuneLiteError::UnsafePath("../a".into()).into(),
                "unsafe path",
            ),
        ] {
            let said = launch_cause(&e).unwrap().1;
            assert!(said.starts_with(cause), "{said}");
        }
        // Names a folder, and the window shows it.
        let named = RuneLiteError::HomeUnusable("/Users/somebody".into());
        assert_eq!(launch_cause(&named.into()), None);
    }

    #[test]
    fn cancelled_sign_in_is_info_not_error() {
        let mut s = Setup::new();
        s.helper = Box::new(|_| HelperResponse::Cancelled);
        let h = s.start();
        let events = h.run(Command::AddAccount);
        assert!(events.contains(&Event::Info("Sign-in cancelled".into())));
        assert!(errors(&events).is_empty());
        assert!(h.settings().accounts.is_empty());
    }

    #[test]
    fn re_sign_in_as_other_account_is_refused_and_revoked() {
        let mut s = Setup::new().with_account("x");
        s.helper = Box::new(|req| captured(req, "u2"));
        s.api.launcher_id_token = Some(token("u2", LAUNCHER_CLIENT_ID, None));
        let h = s.start();
        let events = h.run(Command::ReSignIn { sub: "u1".into() });
        let errs = errors(&events);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].contains("different Jagex account"), "{errs:?}");
        let settings = h.settings();
        assert_eq!(settings.accounts.len(), 1);
        assert_eq!(settings.accounts[0].sub, "u1");
        assert_eq!(h.api.revoked(), ["SEKRIT-refresh"]);
    }

    #[test]
    fn launch_when_offline_reports_offline_and_keeps_account() {
        let mut s = Setup::new().with_account("session-1");
        s.api.list_offline = true;
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(launch_rl());
        let errs = errors(&events);
        assert_eq!(errs.len(), 1);
        assert!(errs[0].contains("can’t be reached"), "{errs:?}");
        assert!(!h.settings().accounts[0].needs_sign_in);
        assert!(launcher.launched.lock().unwrap().is_empty());
    }

    #[test]
    fn launch_when_rejected_marks_needs_sign_in() {
        let s = Setup::new().with_account("stale-session");
        s.api.set_refresh_response(Err(AuthError::Http {
            what: "refreshing",
            status: 401,
        }));
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(launch_rl());
        assert!(last_accounts(&events).unwrap()[0].needs_sign_in);
        assert_eq!(errors(&events), ["Main needs to sign in again"]);
        assert!(h.settings().accounts[0].needs_sign_in);
        assert!(launcher.launched.lock().unwrap().is_empty());
    }

    #[test]
    fn launch_with_valid_session_starts_runelite() {
        let s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(launch_rl());
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(events.contains(&Event::Info("Launched Zezima".into())));
        assert_eq!(
            *launcher.launched.lock().unwrap(),
            [("runelite".to_owned(), "session-1".to_owned())]
        );
        // The refreshed character list (two characters) was saved.
        assert_eq!(h.settings().accounts[0].characters.len(), 2);
    }

    #[test]
    fn closing_the_window_lets_the_current_command_end() {
        let s = Setup::new().with_account("session-1");
        let h = s.start();
        h.tx.send(launch_rl()).unwrap();
        drop(h.tx);
        h.finish.wait(Duration::from_secs(30));
        let events: Vec<_> = h.rx.try_iter().collect();
        assert!(events.contains(&Event::Idle), "{events:?}");
    }

    /// Takes its time to save.
    struct SlowStore {
        logins: MemoryStore,
        saving: Sender<()>,
        saved: Arc<AtomicBool>,
    }

    impl SecretStore for SlowStore {
        fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
            self.logins.load(sub)
        }
        fn save(&self, sub: &str, login: &AccountSecrets) -> Result<(), StoreError> {
            let _ = self.saving.send(());
            std::thread::sleep(Duration::from_millis(300));
            self.logins.save(sub, login)?;
            self.saved.store(true, Ordering::Relaxed);
            Ok(())
        }
        fn delete(&self, sub: &str) -> Result<(), StoreError> {
            self.logins.delete(sub)
        }
    }

    #[test]
    fn closing_the_window_never_loses_a_renewed_login() {
        let mut s = Setup::new().with_account("old");
        let old = s.store.load("u1").unwrap().unwrap();
        let logins = MemoryStore::new();
        logins.save("u1", &old).unwrap();
        s.api.set_refresh_response(Ok(TokenSet {
            access_token: Secret::new("access"),
            refresh_token: Some(Secret::new("new")),
            id_token: None,
        }));
        let (saving, is_saving) = channel();
        let saved = Arc::new(AtomicBool::new(false));
        s.store = Box::new(SlowStore {
            logins,
            saving,
            saved: saved.clone(),
        });
        let h = s.start();
        h.tx.send(launch_rl()).unwrap();
        is_saving.recv().unwrap();
        drop(h.tx);
        // However long it takes.
        h.finish.wait(Duration::ZERO);
        assert!(saved.load(Ordering::Relaxed));
    }

    /// Nobody could end a login that Jagex gave and Lodestone didn't keep.
    #[test]
    fn closing_the_window_never_loses_a_new_login() {
        let mut s = Setup::new();
        let (saving, is_saving) = channel();
        let saved = Arc::new(AtomicBool::new(false));
        s.store = Box::new(SlowStore {
            logins: MemoryStore::new(),
            saving,
            saved: saved.clone(),
        });
        let h = s.start();
        h.tx.send(Command::AddAccount).unwrap();
        is_saving.recv().unwrap();
        drop(h.tx);
        h.finish.wait(Duration::ZERO);
        assert!(saved.load(Ordering::Relaxed));
        let settings = Settings::load(&h.settings_path).unwrap();
        assert_eq!(settings.accounts.len(), 1);
    }

    /// Such as after the settings file was damaged and the user removed it.
    #[test]
    fn a_list_without_accounts_removes_nothing_of_the_characters() {
        // The last one is after the user removed the only account.
        for (is_gone, accounts, stays) in [(true, 0, true), (false, 1, false), (false, 0, false)] {
            let mut s = Setup::new();
            if accounts == 1 {
                s = s.with_account("session");
            }
            s.has_settings = !is_gone;
            let launcher = s.launcher.clone();
            *launcher.kept.lock().unwrap() = vec!["not asked".into()];
            let dir = tempfile::tempdir().unwrap();
            let logs = Logs::new(dir.path().join("logs"), dir.path());
            let who = LaunchIdentity {
                session_id: Secret::new("session"),
                character_id: "of another account".into(),
                display_name: "Copperling".into(),
            };
            logs.begin(Client::RuneLite, &who, "Copperling").unwrap();
            s.logs = Some(Logs::new(dir.path().join("logs"), dir.path()));
            let _h = s.start();
            let kept = launcher.kept.lock().unwrap().clone();
            assert_eq!(kept == ["not asked"], stays);
            assert_eq!(!logs.starts().is_empty(), stays);
        }
    }

    #[test]
    fn a_failure_says_what_to_do() {
        let damaged = install_message("RuneScape", &Rs3Error::DigestMismatch);
        assert_eq!(
            damaged,
            "Couldn't install RuneScape (download was corrupted) — try again"
        );
        let blocked = launch_message(&LaunchError::Spawn("permission denied".into()));
        assert!(blocked.contains("antivirus") && blocked.contains("try again"));
        assert!(blocked.contains("permission denied"));
    }

    #[test]
    fn closing_the_window_does_not_wait_for_a_sign_in() {
        let mut s = Setup::new();
        let (open, opened) = channel();
        let (close, closed) = channel::<()>();
        let closed = Mutex::new(closed);
        s.helper = Box::new(move |_| {
            open.send(()).unwrap();
            let _ = closed.lock().unwrap().recv();
            HelperResponse::Cancelled
        });
        let h = s.start();
        h.tx.send(Command::AddAccount).unwrap();
        opened.recv().unwrap();
        drop(h.tx);
        let start = Instant::now();
        h.finish.wait(Duration::from_secs(30));
        assert!(start.elapsed() < Duration::from_secs(10));
        drop(close);
    }

    #[test]
    fn a_start_that_changes_nothing_does_not_write_the_settings() {
        let h = Setup::new().with_account("session-1").start();
        // The first start still learns about new characters.
        h.run(launch_rl());
        // Saving replaces the file, and would lose this.
        let mut text = std::fs::read(&h.settings_path).unwrap();
        text.extend(b"\n\n");
        std::fs::write(&h.settings_path, &text).unwrap();
        let events = h.run(launch_rl());
        assert!(errors(&events).is_empty(), "{events:?}");
        assert_eq!(std::fs::read(&h.settings_path).unwrap(), text);
    }

    #[test]
    fn a_started_game_is_reported_until_it_ends() {
        let s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        let h = s.start();
        let logs = Logs::new(h._dir.path().join("logs"), h._dir.path());
        // The newest log is that of the last start.
        let started = |id| Event::GameStarted {
            id,
            character_id: "a1".into(),
            character: "Zezima".into(),
            client: "RuneLite",
            front: None,
            stop: Stop::new(|| {}),
            log: logs.starts().first().map(|start| start.file.clone()),
        };
        for id in 0..2 {
            let events = h.run(launch_rl());
            assert!(events.contains(&started(id)), "{events:?}");
        }
        // The first one ends; the worker isn't doing anything.
        launcher.running.lock().unwrap().remove(0);
        let next = h.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let end = |ending| End {
            seconds: 0,
            ending,
            cause: None,
        };
        let closed = |id, ending| Event::GameClosed {
            id,
            end: end(ending),
        };
        assert_eq!(next, closed(0, Ending::Normal));
        // The second one fails.
        let second = launcher.running.lock().unwrap().remove(0);
        let failure = Some(Failure {
            status: "exit status: 1".into(),
            is_crash: false,
        });
        let ended = Ended {
            failure,
            ..Ended::default()
        };
        second.send(ended).unwrap();
        let next = h.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(next, closed(1, Ending::ByItself));
        let endings = logs.starts().into_iter().map(|s| s.end.unwrap().ending);
        assert_eq!(
            endings.collect::<Vec<_>>(),
            [Ending::ByItself, Ending::Normal]
        );
    }

    #[test]
    fn the_logs_of_games_are_looked_after() {
        let s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        let h = s.start();
        let dir = h._dir.path().join("logs");
        let logs = Logs::new(dir.clone(), h._dir.path());
        h.run(launch_rl());
        // One that gets too large is emptied while the game runs.
        let log = dir.join(&logs.starts()[0].file);
        std::fs::write(&log, vec![b'x'; 11 * 1024 * 1024]).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while std::fs::metadata(&log).unwrap().len() > 0 {
            assert!(Instant::now() < end, "it stays too large");
            std::thread::sleep(Duration::from_millis(20));
        }
        // And all of an account go with it.
        launcher.running.lock().unwrap().clear();
        h.run(Command::Remove { sub: "u1".into() });
        assert!(logs.starts().is_empty() && !log.exists());
    }

    #[test]
    fn a_start_that_fails_has_no_log() {
        let mut s = Setup::new().with_account("session-1");
        s.launcher.cannot_start = true;
        let h = s.start();
        h.run(launch_rl());
        let logs = Logs::new(h._dir.path().join("logs"), h._dir.path());
        assert!(logs.starts().is_empty());
    }

    #[test]
    fn what_was_left_is_cleaned_at_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let logs = Logs::new(dir.path().join("logs"), dir.path());
        let id = LaunchIdentity {
            session_id: Secret::new("sess-123"),
            character_id: "a1".into(),
            display_name: "Zezima".into(),
        };
        let log = logs.begin(Client::Hdos, &id, "Zezima").unwrap();
        let file = logs.dir().join(log.file());
        std::fs::write(&file, "sess-123\n").unwrap();
        let mut s = Setup::new().with_account("session-1");
        s.logs = Some(Logs::new(dir.path().join("logs"), dir.path()));
        let _h = s.start();
        let end = Instant::now() + Duration::from_secs(10);
        while std::fs::read_to_string(&file).unwrap() != "<hidden>\n" {
            assert!(Instant::now() < end, "the login stays");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_game_stopped_by_itself_only_when_that_is_sure() {
        use Ending::{ByItself, Normal, Stopped};
        let ending = |client, seconds, is_crash: Option<bool>, stopped, cause| {
            let ended = Ended {
                after: Duration::from_secs(seconds),
                stopped,
                failure: is_crash.map(|is_crash| Failure {
                    status: "1".into(),
                    is_crash,
                }),
            };
            let end = how_it_ended(client, &ended, cause);
            assert_eq!((end.seconds, end.cause), (seconds, cause));
            end.ending
        };
        let rl = Client::RuneLite;
        assert_eq!(ending(rl, 5, None, false, None), Normal);
        assert_eq!(ending(rl, 5, Some(false), false, None), ByItself);
        assert_eq!(ending(rl, 500, Some(false), false, None), Normal);
        assert_eq!(ending(rl, 500, Some(true), false, None), ByItself);
        // Jagex's own may do that after a normal game.
        let rs3 = Client::RuneScape;
        assert_eq!(ending(rs3, 500, Some(true), false, None), Normal);
        let cause = Some(Cause::NoGraphicsCard);
        assert_eq!(ending(rs3, 500, None, false, cause), ByItself);
        assert_eq!(ending(rl, 5, Some(true), true, cause), Stopped);
    }

    #[test]
    fn the_window_is_woken_after_every_event() {
        let (to, events) = channel();
        let woken = Arc::new(Mutex::new(0));
        let count = woken.clone();
        let events_out = Events {
            to,
            wake: Arc::new(move || *count.lock().unwrap() += 1),
        };
        events_out.send(Event::Idle);
        events_out.send(Event::Idle);
        assert_eq!(
            (events.iter().take(2).count(), *woken.lock().unwrap()),
            (2, 2)
        );
    }

    #[test]
    fn verification_failure_says_refusing_to_launch() {
        let mut s = Setup::new().with_account("session-1");
        s.launcher.refuse = true;
        let h = s.start();
        let errs: Vec<String> = errors(&h.run(launch_rl()))
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(
            errs,
            ["Refusing to launch: RuneLite's config could not be read: test"]
        );
    }

    #[test]
    fn rs3_install_failure_blocks_launch() {
        let s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(Command::LaunchRs3 {
            sub: "u1".into(),
            character_id: "a1".into(),
            world: World::Live,
            wrapper: Wrapper::default(),
        });
        let errs = errors(&events);
        assert_eq!(errs.len(), 1);
        assert_eq!(
            errs[0], "Couldn't download RuneScape — check your connection or try again later",
            "{errs:?}"
        );
        assert!(launcher.launched.lock().unwrap().is_empty());
    }

    fn busy(events: &[Event]) -> Vec<&str> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Busy(m) => Some(m.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn first_rs3_install_says_downloading_and_later_checks_say_checking() {
        let launch = || Command::LaunchRs3 {
            sub: "u1".into(),
            character_id: "a1".into(),
            world: World::Live,
            wrapper: Wrapper::default(),
        };
        let h = Setup::new().with_account("session-1").start();
        let events = h.run(launch());
        assert!(
            busy(&events)
                .iter()
                .any(|m| m.starts_with("Downloading RuneScape (first time, ~")),
            "{events:?}"
        );
        std::fs::create_dir_all(h._dir.path().join("rs3").join(RS3_ENTRY)).unwrap();
        let events = h.run(launch());
        assert!(
            busy(&events).contains(&"Checking for RuneScape updates…"),
            "{events:?}"
        );
        assert!(!busy(&events).iter().any(|m| m.starts_with("Downloading")));
    }

    #[test]
    fn sign_in_status_says_to_finish_or_close_the_window() {
        let h = Setup::new().start();
        let events = h.run(Command::AddAccount);
        assert!(
            busy(&events)
                .iter()
                .any(|m| m.ends_with("Finish or close the sign-in window to continue.")),
            "{events:?}"
        );
    }

    #[test]
    fn helper_failure_is_actionable_and_hides_the_reason() {
        let mut s = Setup::new();
        s.helper = Box::new(|_| HelperResponse::Failed {
            reason: "SECRET-detail".into(),
        });
        let events = s.start().run(Command::AddAccount);
        assert_eq!(errors(&events), [LOGIN_START_MESSAGE]);
    }

    #[test]
    fn blocked_host_failure_names_the_host() {
        let mut s = Setup::new();
        s.helper = Box::new(|_| HelperResponse::BlockedHost {
            host: "www.jagex.com".into(),
        });
        let events = s.start().run(Command::AddAccount);
        assert_eq!(
            errors(&events),
            ["The sign-in page needed www.jagex.com, which Lodestone doesn't allow yet"]
        );
    }

    #[test]
    fn common_failures_have_actionable_messages() {
        for e in [
            AuthError::MissingField("code"),
            AuthError::WrongClock,
            AuthError::JwksUnavailable,
        ] {
            let text = Shown::from(e).0;
            assert_eq!(text.matches("try again").count(), 1, "{text}");
        }
        assert_eq!(
            Shown::from(AccountError::Store(StoreError::Refused(-128))).0,
            STORE_MESSAGE
        );
        assert_eq!(
            Shown::from(StoreError::Unavailable("Unlock it first")).0,
            "Unlock it first"
        );
        assert!(
            launch_message(&LaunchError::InvalidRuneLiteOverride)
                .contains("choose it again or click Use official")
        );
        let io = |kind: ErrorKind| install_message("RuneScape", &Rs3Error::Io(kind.into()));
        assert!(io(ErrorKind::StorageFull).contains("disk is full"));
        assert!(io(ErrorKind::PermissionDenied).contains("antivirus"));
        assert!(io(ErrorKind::Other).contains("free disk space"));
    }

    #[test]
    fn rs3_update_check_offline_uses_installed_copy() {
        let s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        let h = s.start();
        std::fs::create_dir_all(h._dir.path().join("rs3").join(RS3_ENTRY)).unwrap();
        let events = h.run(Command::LaunchRs3 {
            sub: "u1".into(),
            character_id: "a1".into(),
            world: World::Live,
            wrapper: Wrapper::default(),
        });
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(events.contains(&Event::Info(
            "Couldn't update RuneScape (network problem); using the installed version".into()
        )));
        assert_eq!(launcher.launched.lock().unwrap().len(), 1);
    }

    #[test]
    fn runelite_download_is_shown_and_its_note_stays_readable() {
        let mut s = Setup::new().with_account("session-1");
        s.launcher.steps = vec![
            Step::Downloading { bytes: 47_200_000 },
            Step::Progress(0.5),
            Step::Note("Couldn't update".into()),
        ];
        let events = s.start().run(launch_rl());
        let what = if platform::CHOOSES_RUNELITE {
            "Downloading RuneLite (~48 MB)…"
        } else {
            "Downloading RuneLite and Java (~48 MB)…"
        };
        assert!(busy(&events).contains(&what));
        assert!(events.contains(&Event::Progress(0.5)));
        let last = &events[events.len() - 2];
        assert_eq!(
            *last,
            Event::Info("Launched Zezima. Couldn't update".into())
        );
    }

    /// Can't keep a login right now.
    struct NoStore;
    impl SecretStore for NoStore {
        fn check(&self) -> Result<(), StoreError> {
            Err(StoreError::Unavailable("Set up a password store"))
        }
        fn load(&self, _: &str) -> Result<Option<AccountSecrets>, StoreError> {
            self.check().map(|()| None)
        }
        fn save(&self, _: &str, _: &AccountSecrets) -> Result<(), StoreError> {
            self.check()
        }
        fn delete(&self, _: &str) -> Result<(), StoreError> {
            self.check()
        }
    }

    #[test]
    fn without_a_store_no_sign_in_starts_and_no_account_is_marked() {
        let mut s = Setup::new().with_account("session-1");
        s.store = Box::new(NoStore);
        s.helper = Box::new(|_| panic!("the sign-in window opened"));
        let h = s.start();
        for cmd in [Command::AddAccount, launch_rl()] {
            assert_eq!(errors(&h.run(cmd)), ["Set up a password store"]);
        }
        assert!(!h.settings().accounts[0].needs_sign_in);
    }

    type MakeRs3Error = fn() -> Rs3Error;

    /// Fails every update check with the error its function builds.
    struct FailsWith(MakeRs3Error);
    impl Rs3Installer for FailsWith {
        fn ensure(
            &self,
            _: &Path,
            _: Option<&str>,
            _: &dyn Fn(f32),
        ) -> Result<InstallOutcome, Rs3Error> {
            Err((self.0)())
        }
    }

    fn rs3_failures() -> Vec<(MakeRs3Error, &'static str)> {
        vec![
            (|| Rs3Error::Http("x".into()), "network problem"),
            (|| Rs3Error::Malformed("x".into()), "unexpected update data"),
            (|| Rs3Error::BadUrl("x".into()), "unexpected update data"),
            (
                || Rs3Error::UnsafePath("x".into()),
                "unexpected update data",
            ),
            (|| Rs3Error::TooLarge("x".into()), "unexpected update data"),
            (|| Rs3Error::DigestMismatch, "download was corrupted"),
            (
                || Rs3Error::SizeMismatch {
                    expected: 1,
                    actual: 2,
                },
                "download was corrupted",
            ),
            (
                || Rs3Error::Io(std::io::Error::other("disk full")),
                "disk problem",
            ),
            (
                || Rs3Error::RestoreFailed {
                    update: "a".into(),
                    restore: "b".into(),
                },
                "disk problem",
            ),
            (
                || Rs3Error::Verify(VerifyError::ConfigUnreadable("x".into())),
                "the download failed verification",
            ),
        ]
    }

    #[test]
    fn the_wrapper_and_the_users_own_jar_reach_the_launcher() {
        let mut s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        s.rs3 = Box::new(InstallsVersion);
        let h = s.start();
        let wrapper = || Wrapper::parse("run %command%").unwrap();
        let jar = Some(PathBuf::from("/own.jar"));
        let (sub, character_id) = ("u1".to_owned(), "a1".to_owned());
        h.run(Command::LaunchRuneLite {
            sub: sub.clone(),
            character_id: character_id.clone(),
            jar: jar.clone(),
            wrapper: wrapper(),
        });
        h.run(Command::LaunchRs3 {
            sub,
            character_id,
            world: World::Live,
            wrapper: wrapper(),
        });
        let run = Some("run".to_owned());
        assert_eq!(
            *launcher.extras.lock().unwrap(),
            [(run.clone(), jar), (run, None)]
        );
    }

    #[test]
    fn hdos_starts_in_the_users_own_home_folder() {
        let mut s = Setup::new().with_account("session-1");
        s.launcher.steps = vec![
            Step::Downloading { bytes: 43_000_000 },
            Step::Note("first the game".into()),
        ];
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(Command::LaunchHdos {
            sub: "u1".into(),
            character_id: "a1".into(),
            wrapper: Wrapper::default(),
        });
        let started = [("hdos in home".to_owned(), "session-1".to_owned())];
        assert_eq!(*launcher.launched.lock().unwrap(), started);
        let is_there = |event| assert!(events.contains(&event), "{events:?}");
        is_there(Event::Busy("Downloading HDOS (~43 MB)…".into()));
        is_there(Event::Info("Launched Zezima. first the game".into()));
        let client = |e: &Event| matches!(e, Event::GameStarted { client: "HDOS", .. });
        assert!(events.iter().any(client));
    }

    #[test]
    fn the_official_old_school_client_installs_and_starts() {
        let launch = || Command::LaunchOldSchool {
            sub: "u1".into(),
            character_id: "a1".into(),
            wrapper: Wrapper::default(),
        };
        let mut s = Setup::new().with_account("session-1");
        s.old_school = Some(Box::new(InstallsVersion));
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(launch());
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(events.contains(&Event::Info("Old School updated to 9.9".into())));
        let started =
            |e: &Event| matches!(e, Event::GameStarted { client, .. } if *client == "Old School");
        assert!(events.iter().any(started), "{events:?}");
        assert_eq!(launcher.launched.lock().unwrap()[0].0, "old school");
        // RS3 has its own version.
        let settings = h.settings();
        assert_eq!(settings.old_school_installed_id.as_deref(), Some("ab12"));
        assert_eq!(settings.rs3_installed_id, None);

        // A system without that client.
        let events = Setup::new().with_account("session-1").start().run(launch());
        assert!(errors(&events)[0].contains("no Old School client"));
    }

    #[test]
    fn a_wrapper_that_cannot_start_is_named() {
        for (wrapper, wanted) in [
            ("runn %command%", "Couldn’t start “runn” — check the launch"),
            ("%command%", "Couldn’t start the game"),
        ] {
            let mut s = Setup::new().with_account("session-1");
            s.launcher.cannot_start = true;
            let events = s.start().run(Command::LaunchRuneLite {
                sub: "u1".into(),
                character_id: "a1".into(),
                jar: None,
                wrapper: Wrapper::parse(wrapper).unwrap(),
            });
            let is_named = |e: &Event| matches!(e, Event::Error(t) if t.contains(wanted));
            assert!(events.iter().any(is_named), "{events:?}");
        }
    }

    #[test]
    fn runelites_options_open_without_a_login() {
        let mut s = Setup::new().with_account("session-1");
        // Not even a session that works is needed.
        s.accounts[0].needs_sign_in = true;
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(Command::ConfigureRuneLite);
        let opened = |e: &Event| matches!(e, Event::Info(t) if t.contains("options open"));
        assert!(events.iter().any(opened), "{events:?}");
        let launched = launcher.launched.lock().unwrap();
        assert_eq!(launched[0].0, "configure");
        assert!(Path::new(&launched[0].1).ends_with("home"));
    }

    #[test]
    fn any_rs3_update_failure_falls_back_to_installed_copy() {
        for (make, reason) in rs3_failures() {
            let mut s = Setup::new().with_account("session-1");
            s.rs3 = Box::new(FailsWith(make));
            let launcher = s.launcher.clone();
            let h = s.start();
            std::fs::create_dir_all(h._dir.path().join("rs3").join(RS3_ENTRY)).unwrap();
            let events = h.run(Command::LaunchRs3 {
                sub: "u1".into(),
                character_id: "a1".into(),
                world: World::Live,
                wrapper: Wrapper::default(),
            });
            assert!(errors(&events).is_empty(), "{reason}: {events:?}");
            let info = format!("Couldn't update RuneScape ({reason}); using the installed version");
            assert!(events.contains(&Event::Info(info)), "{events:?}");
            assert_eq!(launcher.launched.lock().unwrap().len(), 1, "{reason}");
        }
    }

    #[test]
    fn rs3_update_failure_without_installed_copy_blocks_launch() {
        for (make, reason) in rs3_failures() {
            let mut s = Setup::new().with_account("session-1");
            s.rs3 = Box::new(FailsWith(make));
            let launcher = s.launcher.clone();
            let h = s.start();
            let events = h.run(Command::LaunchRs3 {
                sub: "u1".into(),
                character_id: "a1".into(),
                world: World::Live,
                wrapper: Wrapper::default(),
            });
            assert_eq!(errors(&events).len(), 1, "{reason}: {events:?}");
            assert!(launcher.launched.lock().unwrap().is_empty(), "{reason}");
        }
    }

    #[test]
    fn explicit_rs3_update_offline_is_still_an_error() {
        let h = Setup::new().with_account("session-1").start();
        std::fs::create_dir_all(h._dir.path().join("rs3").join(RS3_ENTRY)).unwrap();
        let events = h.run(Command::UpdateRs3);
        assert_eq!(errors(&events).len(), 1, "{events:?}");
    }

    #[test]
    fn unknown_character_is_not_launched() {
        let s = Setup::new().with_account("session-1");
        let launcher = s.launcher.clone();
        let h = s.start();
        let events = h.run(Command::LaunchRuneLite {
            sub: "u1".into(),
            character_id: "nope".into(),
            jar: None,
            wrapper: Wrapper::default(),
        });
        assert_eq!(errors(&events).len(), 1);
        assert!(launcher.launched.lock().unwrap().is_empty());
    }

    #[test]
    fn copies_are_kept_for_the_characters_that_are_there() {
        let mut s = Setup::new().with_account("session-1");
        let character = |id: &str| Character {
            account_id: id.into(),
            display_name: id.into(),
        };
        s.accounts.push(AccountEntry {
            sub: "u2".into(),
            nickname: "Second".into(),
            characters: vec![character("b1"), character("b2")],
            // Its characters come back after a new sign-in.
            needs_sign_in: true,
        });
        let kept = s.launcher.kept.clone();
        let h = s.start();
        assert_eq!(*kept.lock().unwrap(), ["a1", "b1", "b2"]);
        h.run(Command::Remove { sub: "u1".into() });
        assert_eq!(*kept.lock().unwrap(), ["b1", "b2"]);
    }

    #[test]
    fn remove_and_settings_commands_update_settings() {
        let h = Setup::new().with_account("session-1").start();
        let events = h.run(Command::SetRuneLiteApp {
            path: Some("/Applications/RuneLite.app".into()),
        });
        assert!(events.iter().any(|e| matches!(
            e,
            Event::SettingsChanged { runelite_app: Some(p), runelite_found: Some(f), .. }
                if p == Path::new("/Applications/RuneLite.app") && f == p
        )));
        // Damaged choices that were kept apart have the ids of accounts in them.
        let damaged = h.settings_path.with_file_name("window.json.bad");
        std::fs::write(&damaged, "u1").unwrap();
        let events = h.run(Command::Remove { sub: "u1".into() });
        assert!(!damaged.exists());
        assert_eq!(last_accounts(&events).unwrap().len(), 0);
        assert!(h.settings().accounts.is_empty());
        assert_eq!(h.api.revoked(), ["SEKRIT-refresh"]);
    }

    #[test]
    fn a_login_that_may_still_work_isnt_an_ordinary_message() {
        for fails in [false, true] {
            let mut s = Setup::new().with_account("session-1");
            s.api.fail_revoke = fails;
            let h = s.start();
            let events = h.run(Command::Remove { sub: "u1".into() });
            assert!(h.settings().accounts.is_empty());
            let warns = errors(&events).iter().any(|e| e.contains("may still work"));
            assert_eq!(warns, fails, "{events:?}");
        }
    }

    #[test]
    fn worker_survives_a_panicking_command() {
        let mut s = Setup::new().with_account("session-1");
        s.launcher.panic = true;
        let h = s.start();
        let events = h.run(launch_rl());
        assert_eq!(errors(&events), ["Something went wrong; please try again"]);
        assert_eq!(events.last(), Some(&Event::Idle));
        // The worker is still there and serving commands.
        let events = h.run(Command::SetRuneLiteApp { path: None });
        assert!(events.contains(&Event::Info("RuneLite location saved".into())));
    }

    #[test]
    fn runescape_starts_in_the_chosen_world() {
        let mut s = installed(InstallsVersion);
        let worlds = s.launcher.worlds.clone();
        s.rs3 = Box::new(FailsWith(|| Rs3Error::Http("no network".into())));
        let h = s.start();
        for world in [World::PluginTest, World::Live] {
            h.run(Command::LaunchRs3 {
                sub: "u1".into(),
                character_id: "a1".into(),
                world,
                wrapper: Wrapper::default(),
            });
        }
        assert_eq!(*worlds.lock().unwrap(), [World::PluginTest, World::Live]);
    }

    #[test]
    fn rs3_install_is_recorded_in_settings() {
        let mut s = Setup::new();
        s.rs3 = Box::new(InstallsVersion);
        let h = s.start();
        let events = h.run(Command::UpdateRs3);
        assert!(errors(&events).is_empty(), "{events:?}");
        assert!(events.contains(&Event::Progress(0.5)));
        assert!(events.contains(&Event::SettingsChanged {
            runelite_app: None,
            runelite_found: None,
            runelite_version: None,
            rs3_version: Some("9.9".into()),
            old_school_version: None,
        }));
        assert!(events.contains(&Event::Info("RuneScape updated to 9.9".into())));
        let settings = h.settings();
        assert_eq!(settings.rs3_installed_id.as_deref(), Some("ab12"));
        assert_eq!(settings.rs3_installed_version.as_deref(), Some("9.9"));
    }

    // ---- Updates ahead of time ----

    /// A download that goes on until it is stopped.
    struct Endless(Stopper);
    impl Rs3Installer for Endless {
        fn ensure(
            &self,
            _: &Path,
            _: Option<&str>,
            progress: &dyn Fn(f32),
        ) -> Result<InstallOutcome, Rs3Error> {
            progress(0.5);
            let end = Instant::now() + Duration::from_secs(5);
            while self.0.asked().is_none() {
                assert!(Instant::now() < end, "nobody stopped it");
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(Rs3Error::Http("stopped".into()))
        }
    }

    impl Harness {
        /// Until it is done with `client`.
        fn ahead(&self, client: Client) -> Vec<ahead::State> {
            let mut states = vec![];
            loop {
                let event = self.rx.recv_timeout(Duration::from_secs(10)).unwrap();
                let Event::Ahead { client: of, state } = event else {
                    assert!(!matches!(
                        event,
                        Event::Idle | Event::Error(_) | Event::Busy(_)
                    ));
                    continue;
                };
                if of != client {
                    continue;
                }
                states.push(state);
                if !matches!(state, ahead::State::Checking | ahead::State::Downloading(_)) {
                    return states;
                }
            }
        }

        /// Whether the worker leaves the window alone for a while.
        fn is_quiet(&self) -> bool {
            self.rx.recv_timeout(Duration::from_millis(300)).is_err()
        }
    }

    fn installed(rs3: impl Rs3Installer + 'static) -> Setup {
        let mut s = Setup::new().with_account("session-1");
        s.installed = vec![RS3_ENTRY];
        s.rs3 = Box::new(rs3);
        s
    }

    #[test]
    fn what_is_there_is_updated_by_itself() {
        let mut s = installed(InstallsVersion);
        s.keep_ready = true;
        let launcher = s.launcher.clone();
        let h = s.start();
        let states = [
            ahead::State::Checking,
            ahead::State::Downloading(0.5),
            ahead::State::Newest { new: true },
        ];
        assert_eq!(h.ahead(Client::RuneScape), states);
        assert_eq!(h.settings().rs3_installed_version.as_deref(), Some("9.9"));
        // Only once in some hours, and RuneLite was never used here.
        assert!(h.is_quiet());
        assert!(launcher.looks.lock().unwrap().is_empty());
    }

    #[test]
    fn nothing_is_looked_for_when_that_is_off() {
        let h = installed(InstallsVersion).start();
        assert!(h.is_quiet());
        h.tx.send(Command::KeepReady(true)).unwrap();
        h.ahead(Client::RuneScape);
        h.tx.send(Command::KeepReady(false)).unwrap();
        assert!(h.is_quiet());
    }

    #[test]
    fn a_new_computer_downloads_nothing_by_itself() {
        let mut s = Setup::new();
        s.keep_ready = true;
        assert!(s.start().is_quiet());
    }

    #[test]
    fn the_user_can_look_now_and_install() {
        let mut s = installed(InstallsVersion);
        s.launcher.version = Some("1.0".into());
        let launcher = s.launcher.clone();
        let h = s.start();
        h.tx.send(Command::GetReady(None)).unwrap();
        let newest = ahead::State::Newest { new: false };
        assert_eq!(h.ahead(Client::RuneLite), [ahead::State::Checking, newest]);
        assert_eq!(*launcher.looks.lock().unwrap(), [true]);
        h.ahead(Client::RuneScape);

        let mut s = Setup::new();
        s.rs3 = Box::new(InstallsVersion);
        let h = s.start();
        h.tx.send(Command::GetReady(Some(Client::RuneScape)))
            .unwrap();
        let newest = ahead::State::Newest { new: true };
        assert_eq!(h.ahead(Client::RuneScape).last(), Some(&newest));
    }

    #[test]
    fn it_waits_while_a_game_is_open() {
        let mut s = installed(InstallsVersion);
        let running = s.launcher.running.clone();
        s.launcher.version = Some("1.0".into());
        let h = s.start();
        h.run(launch_rl());
        h.tx.send(Command::KeepReady(true)).unwrap();
        assert!(h.is_quiet());
        running.lock().unwrap().clear();
        h.ahead(Client::RuneScape);
    }

    impl Harness {
        /// Until it downloads this one.
        fn downloads(&self, client: Client) {
            let state = ahead::State::Downloading(0.5);
            let wanted = Event::Ahead { client, state };
            while self.rx.recv_timeout(Duration::from_secs(10)).unwrap() != wanted {}
        }
    }

    #[test]
    fn a_start_stops_the_download_and_it_goes_on_later() {
        let stopper = Stopper::default();
        let mut s = installed(Endless(stopper.clone()));
        (s.keep_ready, s.stopper) = (true, stopper.clone());
        let running = s.launcher.running.clone();
        let h = s.start();
        h.downloads(Client::RuneScape);
        stopper.make_room(Some(Client::RuneLite));
        // The start takes a moment to get there.
        std::thread::sleep(Duration::from_millis(50));
        let events = h.run(launch_rl());
        let state = ahead::State::Later;
        assert!(events.contains(&Event::Ahead {
            client: Client::RuneScape,
            state
        }));
        assert!(events.contains(&Event::Info("Launched Zezima".into())));
        running.lock().unwrap().clear();
        h.downloads(Client::RuneScape);
        stopper.pause(Client::RuneScape);
        assert_eq!(h.ahead(Client::RuneScape), [ahead::State::Paused]);
    }

    #[test]
    fn what_the_user_asked_for_goes_on_later_too() {
        let stopper = Stopper::default();
        let mut s = installed(Endless(stopper.clone()));
        s.stopper = stopper.clone();
        let running = s.launcher.running.clone();
        let h = s.start();
        // Nothing to look for by itself for some hours.
        h.tx.send(Command::KeepReady(true)).unwrap();
        h.downloads(Client::RuneScape);
        stopper.pause(Client::RuneScape);
        h.ahead(Client::RuneScape);

        h.tx.send(Command::GetReady(Some(Client::RuneScape)))
            .unwrap();
        h.downloads(Client::RuneScape);
        stopper.make_room(Some(Client::RuneLite));
        h.run(launch_rl());
        running.lock().unwrap().clear();
        h.downloads(Client::RuneScape);
        stopper.close();
    }

    #[test]
    fn a_look_that_the_user_asked_for_stays_one() {
        // Without that, RuneLite is only looked for once a day.
        let stopper = Stopper::default();
        let mut s = installed(JustTooLate(stopper.clone(), false.into()));
        s.launcher.version = Some("1.0".into());
        (s.keep_ready, s.stopper) = (true, stopper.clone());
        let launcher = s.launcher.clone();
        let h = s.start();
        h.ahead(Client::RuneScape);
        h.run(Command::SetRuneLiteApp { path: None });
        assert!(h.is_quiet());
        launcher.looks.lock().unwrap().clear();
        stopper.make_room(None);
        h.tx.send(Command::GetReady(None)).unwrap();
        assert_eq!(h.ahead(Client::RuneLite), [ahead::State::Later]);
        h.ahead(Client::RuneScape);
        h.run(Command::SetRuneLiteApp { path: None });
        h.ahead(Client::RuneLite);
        h.ahead(Client::RuneScape);
        assert_eq!(*launcher.looks.lock().unwrap(), [true]);
    }

    #[test]
    fn who_installs_a_client_hears_why_that_failed() {
        let mut s = Setup::new();
        s.rs3 = Box::new(FailsWith(|| Rs3Error::DigestMismatch));
        let h = s.start();
        h.tx.send(Command::GetReady(Some(Client::RuneScape)))
            .unwrap();
        let text = install_message("RuneScape", &Rs3Error::DigestMismatch);
        let error = Event::Error(text);
        while h.rx.recv_timeout(Duration::from_secs(10)).unwrap() != error {}
    }

    /// The user wants something just before this one is done.
    struct JustTooLate(Stopper, AtomicBool);
    impl Rs3Installer for JustTooLate {
        fn ensure(
            &self,
            _: &Path,
            _: Option<&str>,
            _: &dyn Fn(f32),
        ) -> Result<InstallOutcome, Rs3Error> {
            if !self.1.swap(true, Ordering::Relaxed) {
                self.0.make_room(None);
            }
            Ok(InstallOutcome::UpToDate)
        }
    }

    #[test]
    fn the_clients_after_it_do_not_wait_for_hours() {
        let stopper = Stopper::default();
        let mut s = installed(InstallsVersion);
        let program = Official::OldSchool.program().entry;
        let old_school = PathBuf::from("oldschool").join(program);
        s.installed
            .push(old_school.to_str().unwrap().to_owned().leak());
        s.old_school = Some(Box::new(JustTooLate(stopper.clone(), false.into())));
        s.stopper = stopper.clone();
        let h = s.start();
        h.tx.send(Command::KeepReady(true)).unwrap();
        let newest = ahead::State::Newest { new: false };
        assert_eq!(h.ahead(Client::OldSchool).last(), Some(&newest));
        assert_eq!(h.ahead(Client::RuneScape), [ahead::State::Later]);
        assert!(h.is_quiet());
        // Something short.
        let sub = "nobody".to_owned();
        h.run(Command::Remove { sub });
        let newest = ahead::State::Newest { new: true };
        assert_eq!(h.ahead(Client::RuneScape).last(), Some(&newest));
    }

    #[test]
    fn a_paused_download_waits_for_the_user() {
        let stopper = Stopper::default();
        let mut s = installed(Endless(stopper.clone()));
        s.stopper = stopper.clone();
        let h = s.start();
        for _ in 0..2 {
            h.tx.send(Command::GetReady(None)).unwrap();
            h.downloads(Client::RuneScape);
            stopper.pause(Client::RuneScape);
            assert_eq!(h.ahead(Client::RuneScape), [ahead::State::Paused]);
            h.tx.send(Command::KeepReady(true)).unwrap();
            assert!(h.is_quiet());
        }
    }

    /// Stops the first time.
    struct InstallsSecondTime(Endless, AtomicBool);
    impl Rs3Installer for InstallsSecondTime {
        fn ensure(
            &self,
            dir: &Path,
            installed_id: Option<&str>,
            progress: &dyn Fn(f32),
        ) -> Result<InstallOutcome, Rs3Error> {
            match self.1.swap(true, Ordering::Relaxed) {
                false => self.0.ensure(dir, installed_id, progress),
                true => Ok(InstallOutcome::UpToDate),
            }
        }
    }

    #[test]
    fn a_start_also_ends_the_pause() {
        let stopper = Stopper::default();
        let endless = Endless(stopper.clone());
        let mut s = installed(InstallsSecondTime(endless, false.into()));
        s.stopper = stopper.clone();
        let h = s.start();
        h.tx.send(Command::GetReady(None)).unwrap();
        h.downloads(Client::RuneScape);
        stopper.pause(Client::RuneScape);
        h.ahead(Client::RuneScape);
        let newest = Event::Ahead {
            client: Client::RuneScape,
            state: ahead::State::Newest { new: false },
        };
        assert!(h.run(Command::UpdateRs3).contains(&newest));
        h.tx.send(Command::KeepReady(true)).unwrap();
        h.ahead(Client::RuneScape);
    }

    #[test]
    fn a_start_of_runelite_tells_that_it_is_the_newest() {
        let newest = Event::Ahead {
            client: Client::RuneLite,
            state: ahead::State::Newest { new: false },
        };
        let h = Setup::new().with_account("session-1").start();
        assert!(h.run(launch_rl()).contains(&newest));
        // It couldn't look for a newer one.
        let mut s = Setup::new().with_account("session-1");
        s.launcher.steps = vec![Step::Note("using the old one".into())];
        assert!(!s.start().run(launch_rl()).contains(&newest));

        // It may not have looked, and what the user asked for didn't work yet.
        let stopper = Stopper::default();
        let mut s = installed(JustTooLate(stopper.clone(), false.into()));
        s.launcher.version = Some("1.0".into());
        s.stopper = stopper.clone();
        let launcher = s.launcher.clone();
        let h = s.start();
        stopper.make_room(None);
        h.tx.send(Command::GetReady(Some(Client::RuneLite)))
            .unwrap();
        assert_eq!(h.ahead(Client::RuneLite), [ahead::State::Later]);
        assert!(!h.run(launch_rl()).contains(&newest));
        launcher.running.lock().unwrap().clear();
        h.tx.send(Command::KeepReady(true)).unwrap();
        h.ahead(Client::RuneLite);
        assert_eq!(*launcher.looks.lock().unwrap(), [true]);
    }

    struct FailsAfter(Option<f32>, MakeRs3Error);
    impl Rs3Installer for FailsAfter {
        fn ensure(
            &self,
            _: &Path,
            _: Option<&str>,
            progress: &dyn Fn(f32),
        ) -> Result<InstallOutcome, Rs3Error> {
            self.0.into_iter().for_each(progress);
            Err((self.1)())
        }
    }

    #[test]
    fn a_download_that_is_no_good_is_not_repeated_all_day() {
        const MINUTE: i64 = 60;
        let offline: MakeRs3Error = || Rs3Error::Http("no network".into());
        for (part, error, again) in [
            (None, offline, 31 * MINUTE),
            (Some(0.9), offline, 4 * 60 * MINUTE),
            (Some(1.0), || Rs3Error::DigestMismatch, 24 * 60 * MINUTE),
        ] {
            let mut s = installed(FailsAfter(part, error));
            s.keep_ready = true;
            let clock = s.clock.clone();
            let h = s.start();
            let failed = Some(&ahead::State::Failed);
            assert_eq!(h.ahead(Client::RuneScape).last(), failed);
            clock.fetch_add(again - 2 * MINUTE, Ordering::Relaxed);
            assert!(h.is_quiet(), "{again}");
            // That was a look at the others.
            let more = if again > DAY / 2 {
                5 * 60 * MINUTE
            } else {
                2 * MINUTE
            };
            clock.fetch_add(more, Ordering::Relaxed);
            assert_eq!(h.ahead(Client::RuneScape).last(), failed);
            // The clock was wrong.
            clock.fetch_sub(400 * DAY, Ordering::Relaxed);
            assert_eq!(h.ahead(Client::RuneScape).last(), failed);
        }
    }

    #[test]
    fn a_client_that_was_thrown_away_is_not_there() {
        let mut s = Setup::new();
        s.rs3 = Box::new(InstallsVersion);
        let h = s.start();
        h.run(Command::UpdateRs3);
        let version = |events: &[Event]| {
            events.iter().rev().find_map(|e| match e {
                Event::SettingsChanged { rs3_version, .. } => Some(rs3_version.clone()),
                _ => None,
            })
        };
        let look = Command::SetRuneLiteApp { path: None };
        assert_eq!(version(&h.run(look.clone())), Some(Some("9.9".into())));
        std::fs::remove_dir_all(h.settings_path.with_file_name("rs3")).unwrap();
        assert_eq!(version(&h.run(look)), Some(None));
    }

    #[test]
    fn closing_does_not_wait_for_a_download_ahead_of_time() {
        let stopper = Stopper::default();
        let mut s = installed(Endless(stopper.clone()));
        (s.keep_ready, s.stopper) = (true, stopper);
        let h = s.start();
        while !matches!(h.rx.recv().unwrap(), Event::Ahead { .. }) {}
        let before = Instant::now();
        drop(h.tx);
        h.finish.wait(Duration::from_secs(4));
        assert!(before.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn trouble_with_updates_ahead_of_time_bothers_nobody() {
        let mut s = installed(FailsWith(|| Rs3Error::Http("no network".into())));
        s.launcher.version = Some("1.0".into());
        s.launcher.panic = true;
        s.keep_ready = true;
        let h = s.start();
        let failed = [ahead::State::Checking, ahead::State::Failed];
        assert_eq!(h.ahead(Client::RuneLite), failed);
        assert_eq!(h.ahead(Client::RuneScape), failed);
        assert!(h.is_quiet());
    }

    #[test]
    fn re_sign_in_same_account_clears_needs_sign_in() {
        let mut s = Setup::new().with_account("dead-session");
        s.accounts[0].needs_sign_in = true;
        let h = s.start();
        let events = h.run(Command::ReSignIn { sub: "u1".into() });
        assert!(errors(&events).is_empty(), "{events:?}");
        let accounts = last_accounts(&events).unwrap();
        assert_eq!(accounts.len(), 1);
        assert!(!accounts[0].needs_sign_in);
        assert!(!h.settings().accounts[0].needs_sign_in);
        assert!(h.api.revoked().is_empty());
    }

    #[test]
    fn invalid_settings_file_is_reported_and_left_alone() {
        let h = Setup::new().start();
        std::fs::write(&h.settings_path, "not json").unwrap();
        let events = h.run(Command::AddAccount);
        assert_eq!(errors(&events).len(), 1);
        assert_eq!(std::fs::read(&h.settings_path).unwrap(), b"not json");
    }

    #[test]
    fn events_never_contain_secrets() {
        let mut all = vec![];
        let collect = |h: &Harness, cmds: Vec<Command>, all: &mut Vec<Event>| {
            for c in cmds {
                all.extend(h.run(c));
            }
        };
        // Sign-in, launches with a working session, removal.
        let h = Setup::new().start();
        collect(
            &h,
            vec![
                Command::AddAccount,
                launch_rl(),
                Command::LaunchRs3 {
                    sub: "u1".into(),
                    character_id: "a1".into(),
                    world: World::Live,
                    wrapper: Wrapper::default(),
                },
                Command::Remove { sub: "u1".into() },
            ],
            &mut all,
        );
        // A dead session that renewal cannot fix.
        let s = Setup::new().with_account("SEKRIT-session");
        s.api.set_refresh_response(Err(AuthError::Http {
            what: "refreshing",
            status: 401,
        }));
        collect(&s.start(), vec![launch_rl()], &mut all);
        // Offline, a refused launch, cancelled and failed sign-ins.
        let mut s = Setup::new().with_account("SEKRIT-session");
        s.api.list_offline = true;
        collect(&s.start(), vec![launch_rl()], &mut all);
        let mut s = Setup::new().with_account("session-1");
        s.launcher.refuse = true;
        collect(&s.start(), vec![launch_rl()], &mut all);
        let mut s = Setup::new();
        s.helper = Box::new(|_| HelperResponse::Cancelled);
        collect(&s.start(), vec![Command::AddAccount], &mut all);
        let mut s = Setup::new();
        s.helper = Box::new(|req| {
            // A state mismatch: the callback is rejected.
            let HelperResponse::Captured {
                consent_callback, ..
            } = captured(req, "u1")
            else {
                unreachable!()
            };
            HelperResponse::Captured {
                launcher_callback: Secret::new(format!(
                    "{LAUNCHER_REDIRECT}?code=SEKRIT-code&state=SEKRIT-state"
                )),
                consent_callback,
            }
        });
        collect(&s.start(), vec![Command::AddAccount], &mut all);

        assert!(all.len() > 20);
        assert!(!errors(&all).is_empty());
        for e in &all {
            let text = format!("{e:?}");
            for needle in ["SEKRIT", "session-1", "eyJ", "access"] {
                assert!(!text.contains(needle), "{needle} leaked in {text}");
            }
        }
    }
}
