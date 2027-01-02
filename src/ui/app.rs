//! The launcher window: what it knows and what happens to it. Each region is
//! drawn by its own file. All slow work happens elsewhere: the worker signs in
//! and starts games, the loader fetches news and pictures.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, ColorImage, Id, Rect, TextureHandle, TextureOptions, UiBuilder, Vec2, vec2,
};
use image::RgbImage;
use url::Url;

use super::banner::Unrolling;
use super::game_files::GameFiles;
use super::graphics::Checked;
use super::groups::{self, GroupDraft};
use super::makeover::Part;
use super::outside::{MakeShortcut, Outside};
use super::pad::{self, Pad};
use super::ready::Ready;
use super::running::AskedToStop;
use super::settings::{self, Page};
use super::status::Light;
use super::stray::StrayClicks;
use super::updating::Updating;
use super::wear::Wearing;
use super::what_happened::History;
use super::{surface, theme, widgets};
use crate::auth::api::Character;
use crate::clients::Client;
use crate::clients::ahead::Stopper;
use crate::clients::game_log::{End, Ending};
use crate::clients::launch::{Front, Stop};
use crate::clients::rs3::World;
use crate::clients::wrapper::{Wrapper, WrapperError};
use crate::controller::{Command, Event, Finish};
use crate::feeds::loader::{Got, Loader, Piece, Want};
use crate::feeds::news::Post;
use crate::feeds::notice::{Notice, Restart};
use crate::feeds::servers::Servers;
use crate::feeds::update::Version;
use crate::feeds::{DRAGONWILDS_IN_STEAM, Game};
use crate::gamepad::Gamepad;
use crate::gods::GodWall;
use crate::platform;
use crate::preferences::{Background, Chosen, Lost, Preferences, Saver, Start, Theme};
use crate::settings::AccountEntry;
use crate::shortcut::Wish;
use crate::startup::Startup;
use crate::tray::{Asked, Tray};
use crate::update::{Update, Updater};

/// How long a message stays once somebody can see it.
const MESSAGE_SECONDS: f64 = 7.0;
/// For the worker and the disk, when Lodestone closes.
pub const FINISHING: Duration = Duration::from_secs(5);
const LOST_PREFERENCES: &str = "Your choices for this window couldn’t be read, so they are the usual ones again. The old file is kept as window.json.bad, next to log.txt";
const UNREAD_PREFERENCES: &str = "Your choices for this window couldn’t be read. They are still there: restart Lodestone to try again. What you change until then isn’t saved";
const OPENING: Duration = Duration::from_secs(10);
const NOTICE_SECONDS: f64 = 5.0 * 60.0;
const SERVERS_SECONDS: f64 = 2.0 * 60.0;
const UPDATE_SECONDS: f64 = 24.0 * 60.0 * 60.0;
/// Around announced work: a restart can take only a minute.
const SOON_SECONDS: f64 = 30.0;
/// Without an answer from the servers it asks this often in a row so soon. On
/// some networks there never comes one.
const SOON_TRIES: u32 = 4;
const FAILED_NEWS_SECONDS: f64 = 60.0;
/// The feeds ask not to be read more often.
const NEWS_SECONDS: f64 = 30.0 * 60.0;
/// Below this the news gets two columns and the play panel is narrower.
const WIDE: f32 = 860.0;
pub const START_SIZE: Vec2 = vec2(1240.0, 850.0);
/// Quick launch needs less.
pub const SIMPLE_SIZE: Vec2 = vec2(720.0, 656.0);
/// The least room that everything fits in.
const SMALLEST: Vec2 = vec2(650.0, 460.0);

pub type Today = Box<dyn Fn() -> i64>;
pub type OpenAddress = Arc<dyn Fn(&str) -> std::io::Result<()> + Send + Sync>;

/// The last look for a newer Lodestone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Check {
    NotYet,
    Running,
    Failed,
    Done,
}

/// Whoever comes first waits for the worker.
pub type SharedFinish = Rc<RefCell<Option<Finish>>>;
pub type Reopen = Rc<RefCell<Option<Update>>>;

/// What the window works with, so tests can use their own.
pub struct Parts {
    pub commands: Sender<Command>,
    pub events: Receiver<Event>,
    pub loader: Loader,
    /// The folder with what games said.
    pub logs: PathBuf,
    /// Where `prefs` is saved.
    pub preferences: PathBuf,
    pub prefs: Preferences,
    /// They were there, but could not be read.
    pub lost_prefs: Option<Lost>,
    pub finish: SharedFinish,
    /// Of updates ahead of time.
    pub stopper: Stopper,
    pub open_address: OpenAddress,
    /// The day, as `PlayButton` counts them.
    pub today: Today,
    /// The system is set to show less movement. Its answer may come later.
    pub less_motion: Arc<AtomicBool>,
    /// Programs can be given a graphics card on this system.
    pub has_graphics: bool,
    pub startup: Box<dyn Startup>,
    pub tray: Option<Box<dyn Tray>>,
    pub gamepad: Box<dyn Gamepad>,
    /// What this Lodestone was started for.
    pub wish: Option<Wish>,
    /// `None` where no shortcut can be made.
    pub shortcuts: Option<Arc<MakeShortcut>>,
    /// `None` when this Lodestone can't replace itself.
    pub updater: Option<Arc<dyn Updater>>,
    /// Then Lodestone doesn't look for newer versions itself.
    pub updated_by_system: bool,
    /// The update to open when the window has closed.
    pub reopen: Reopen,
    /// What came of the update that it was closed for.
    pub updated: Option<Result<String, String>>,
}

/// What the worker is doing for us.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Task {
    /// Shown on the Play button of that tab.
    Launch(Game),
    /// Shown in the settings.
    UpdateRs3,
    UpdateOldSchool,
    /// Shown as a message.
    Other,
}

pub(super) struct Message {
    pub text: String,
    pub is_error: bool,
    /// The clock of egui stands still while the window is hidden.
    pub said: Instant,
    /// Set once it can be seen.
    pub until: Option<f64>,
}

pub(super) enum Feed {
    Loading,
    Failed,
    Posts(Vec<Post>),
}

pub(super) struct News {
    pub feed: Feed,
    asked_at: f64,
}

pub(super) enum Picture {
    Loading,
    Failed,
    Ready(TextureHandle),
}

pub(super) enum Dialog {
    Settings(Page),
    Account {
        sub: String,
        removing: bool,
    },
    /// The last starts of games, and their logs.
    WhatHappened,
    /// Makes or changes a group: `group_draft`.
    Group,
}

/// A launch command that isn't saved.
pub(super) struct Draft {
    pub text: String,
    pub error: Option<WrapperError>,
}

/// What to choose in the system's file dialog.
#[derive(Clone)]
pub(super) enum Pick {
    RuneLiteApp,
    RuneLiteJar,
    Wall,
}

pub(super) struct Picked(Pick, PathBuf);

/// What the Play button does right now.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Play {
    InSteam,
    SignIn,
    SignInAgain(String),
    Start { sub: String, character_id: String },
    NoCharacter,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum StartState {
    Ready,
    /// For an earlier one.
    Waiting,
    /// With how far a download is.
    Starting(Option<f32>),
}

pub(super) struct RunningGame {
    pub character_id: String,
    pub id: u64,
    pub character: String,
    pub client: &'static str,
    pub front: Option<Front>,
    pub stop: Stop,
    /// The user stopped it, and it is still there.
    pub stopping: bool,
    /// When to bring it to the front, in case it asks the user something.
    pub show_at: Option<f64>,
    /// The name of its log.
    pub log: Option<String>,
}

/// A game that stopped by itself.
pub(super) struct Crash {
    pub game: RunningGame,
    pub end: End,
}

/// A download that goes on. The times are those of egui, in seconds.
pub(super) struct Download {
    /// From 0 to 1.
    pub(super) part: f32,
    /// When data last came in. Filled in when the window is drawn: the clock
    /// stands still while it is hidden.
    latest: Option<f64>,
}

impl Download {
    const SILENT: f64 = 5.0;

    pub(super) fn new(part: f32) -> Self {
        Self {
            part: part.clamp(0.0, 1.0),
            latest: None,
        }
    }

    /// Nothing comes in, while there is more to come.
    pub(super) fn is_silent(&self, now: f64) -> bool {
        let is_late = self.latest.is_some_and(|at| now - at >= Self::SILENT);
        self.part < 1.0 && is_late
    }

    /// Returns when it becomes silent, if nothing else happens.
    fn look(&mut self, now: f64) -> Option<Duration> {
        let latest = *self.latest.get_or_insert(now);
        let left = latest + Self::SILENT - now;
        (left > 0.0).then(|| Duration::from_secs_f64(left))
    }
}

pub(super) const STOPPED: &str = "Something stopped working — restart Lodestone";

pub struct LodestoneApp {
    pub(super) commands: Sender<Command>,
    events: Receiver<Event>,
    pub(super) loader: Loader,
    pub(super) logs: PathBuf,
    pub(super) saver: Saver,
    /// The worker, to let it finish. Shared with who opened the window.
    finish: SharedFinish,
    open_address: OpenAddress,
    pub(super) today: Today,
    pub(super) less_motion: Arc<AtomicBool>,
    /// What Play looks like now.
    pub(super) wearing: Wearing,
    pub(super) unrolling: Unrolling,
    startup: Box<dyn Startup>,
    pub(super) tray: Option<Box<dyn Tray>>,
    pub(super) outside: Outside,
    pub(super) updater: Option<Arc<dyn Updater>>,
    pub(super) updated_by_system: bool,
    pub(super) updating: Option<Updating>,
    pub(super) update_failed: bool,
    pub(super) reopen: Reopen,
    /// The next close is for real.
    pub(super) quitting: bool,
    /// The window is hidden, so nothing has to be drawn or loaded.
    pub(super) in_tray: bool,
    /// The newest Lodestone, also when it is this one.
    pub(super) newest: Option<Version>,
    newest_asked_at: Option<f64>,
    pub(super) check: Check,
    pub(super) checked_at: Option<f64>,
    /// When the user last asked for it.
    pub(super) check_clicked_at: Option<f64>,
    /// Looked up again each time the settings open.
    pub(super) starts_by_itself: Option<bool>,
    pub(super) prefs: Preferences,
    /// Not while the file has choices that could not be read.
    may_save: bool,

    pub(super) accounts: Vec<AccountEntry>,
    pub(super) has_accounts_list: bool,
    pub(super) runelite_app: Option<PathBuf>,
    pub(super) runelite_found: Option<PathBuf>,
    pub(super) runelite_version: Option<String>,
    pub(super) rs3_version: Option<String>,
    pub(super) old_school_version: Option<String>,
    pub(super) running: Vec<RunningGame>,
    /// Which games the user may want to stop.
    pub(super) asked_to_stop: Option<AskedToStop>,
    /// Those that stopped by themselves, until the user closes the message.
    pub(super) crashes: Vec<Crash>,
    /// The space that their message takes.
    pub(super) crash_height: f32,
    /// Where the messages are.
    pub(super) card: Option<Rect>,
    /// What the messages leave free below them.
    pub(super) bottom: f32,
    pub(super) history: History,
    pub(super) game_files: GameFiles,
    /// See `Steam::has_us`.
    pub(super) in_steam: Option<bool>,
    pub(super) pad: Pad,
    /// Where Play on Home goes to for RuneScape, until Lodestone closes.
    pub(super) world: World,
    /// Those of `settings::folders` that are there.
    pub(super) folders: Vec<PathBuf>,
    /// Settings has a page about graphics cards.
    pub(super) has_graphics: bool,
    pub(super) graphics: Checked,

    /// What the worker is busy with, until it reports `Idle`.
    pub(super) task: Option<Task>,
    /// Games to start. The worker is at the first while `task` is `Launch`.
    pub(super) starts: VecDeque<Start>,
    /// Commands that the worker got while it was busy. Each ends with an
    /// `Idle` of its own.
    pub(super) queued: usize,
    pub(super) busy_text: String,
    pub(super) download: Option<Download>,
    pub(super) ready: Ready,
    pub(super) worker_gone: bool,
    placed: bool,
    /// To go back to from Quick launch.
    full_size: Option<Vec2>,
    pub(super) message: Option<Message>,

    pub(super) news: BTreeMap<Game, News>,
    pub(super) pictures: HashMap<Url, Picture>,
    pub(super) notices: BTreeMap<Game, Notice>,
    /// The one that is shown in full: it is longer than three lines.
    pub(super) long_notice: Option<Game>,
    notices_asked_at: Option<f64>,
    pub(super) servers: BTreeMap<Game, Servers>,
    pub(super) servers_asked_at: BTreeMap<Game, f64>,
    /// How often in a row they gave no answer.
    servers_silent: BTreeMap<Game, u32>,
    restarts: BTreeMap<Game, Restart>,
    wall: Option<(Background, TextureHandle)>,
    pub(super) god_pictures: HashMap<Piece, Picture>,
    /// Where the settings open: as they were left.
    pub(super) settings_page: Page,
    /// What the page Makeover Mage shows.
    pub(super) makeover: Part,
    /// The page with the banners has scrolled to the one that hangs.
    pub(super) god_found: bool,
    /// The wall of a god that was painted last.
    pub(super) painted_wall: GodWall,
    /// The background that is being loaded, and what to go back to.
    pub(super) wall_wanted: Option<Background>,
    /// A picture of the user's own is being read and copied.
    pub(super) copying_wall: bool,
    pub(super) previews: BTreeMap<Background, Picture>,

    pub(super) dialog: Option<Dialog>,
    /// The group that is being made or changed.
    pub(super) group_draft: GroupDraft,
    /// For the button that makes a group.
    pub(super) keyboard_to_groups: bool,
    /// Launch commands that are being written, or can't be used as they are.
    pub(super) drafts: BTreeMap<Client, Draft>,
    /// What gets the keyboard back when the dialog closes, if it came from there.
    pub(super) opened_from: Option<Id>,
    /// The keyboard goes to a dialog that just opened.
    pub(super) focus_dialog: bool,
    /// What to choose once this frame is drawn.
    pub(super) pick: Option<Pick>,
    /// Gives the user's choice when the file dialog closes.
    pub(super) picking: Option<Receiver<Picked>>,
    opening: Vec<Receiver<String>>,
}

impl LodestoneApp {
    pub fn new(ctx: &egui::Context, parts: Parts) -> Self {
        theme::apply(ctx, &parts.prefs);
        ctx.add_plugin(StrayClicks::default());
        let mut app = Self {
            commands: parts.commands,
            events: parts.events,
            loader: parts.loader,
            logs: parts.logs,
            saver: Saver::new(parts.preferences, {
                let ctx = ctx.clone();
                move || ctx.request_repaint()
            }),
            finish: parts.finish,
            open_address: parts.open_address,
            today: parts.today,
            less_motion: parts.less_motion,
            wearing: Wearing {
                shown: parts.prefs.play_button.wear(),
            },
            startup: parts.startup,
            tray: parts.tray,
            outside: Outside::new(parts.wish, parts.shortcuts),
            updater: parts.updater,
            updated_by_system: parts.updated_by_system,
            updating: None,
            update_failed: false,
            reopen: parts.reopen,
            quitting: false,
            in_tray: false,
            newest: None,
            newest_asked_at: None,
            check: Check::NotYet,
            checked_at: None,
            check_clicked_at: None,
            starts_by_itself: None,
            accounts: vec![],
            has_accounts_list: false,
            runelite_app: None,
            runelite_found: None,
            runelite_version: None,
            rs3_version: None,
            old_school_version: None,
            running: vec![],
            asked_to_stop: None,
            crashes: vec![],
            crash_height: 0.0,
            card: None,
            bottom: 0.0,
            history: History::default(),
            game_files: GameFiles::default(),
            in_steam: None,
            pad: Pad::new(parts.gamepad),
            world: World::default(),
            folders: vec![],
            has_graphics: parts.has_graphics,
            graphics: Checked::default(),
            // The worker reports the accounts, then `Idle`.
            task: Some(Task::Other),
            starts: VecDeque::new(),
            queued: 0,
            busy_text: String::new(),
            download: None,
            ready: Ready::new(parts.stopper),
            unrolling: Unrolling::HANGS,
            worker_gone: false,
            placed: false,
            full_size: None,
            message: None,
            news: BTreeMap::new(),
            pictures: HashMap::new(),
            notices: BTreeMap::new(),
            long_notice: None,
            notices_asked_at: None,
            servers: BTreeMap::new(),
            servers_asked_at: BTreeMap::new(),
            servers_silent: BTreeMap::new(),
            restarts: BTreeMap::new(),
            wall: None,
            god_pictures: HashMap::new(),
            settings_page: Page::Makeover,
            makeover: Part::default(),
            god_found: false,
            painted_wall: GodWall::default(),
            wall_wanted: None,
            copying_wall: false,
            previews: BTreeMap::new(),
            dialog: None,
            group_draft: GroupDraft::default(),
            keyboard_to_groups: false,
            drafts: BTreeMap::new(),
            opened_from: None,
            focus_dialog: false,
            pick: None,
            picking: None,
            opening: vec![],
            prefs: parts.prefs,
            may_save: true,
        };
        match parts.updated {
            Some(Ok(version)) => app.say(format!("Lodestone is updated to {version}")),
            Some(Err(why)) => app.stop_updating(&why),
            None => {}
        }
        if let Some(lost) = parts.lost_prefs {
            app.take_lost(lost);
        }
        app.update_tray();
        app.offer();
        app.ask_wall();
        // Also shown at news without a picture.
        app.loader.ask(Want::Preview(Background::Castle));
        app
    }

    /// The choices of an earlier run couldn't be read.
    pub(super) fn take_lost(&mut self, lost: Lost) {
        self.may_save = lost == Lost::KeptAside;
        self.add_error(match lost {
            Lost::KeptAside => LOST_PREFERENCES,
            Lost::StillThere => UNREAD_PREFERENCES,
        });
    }

    // ---- What happens to the window ----

    pub(super) fn send(&mut self, task: Task, command: Command) {
        self.message = None;
        self.download = None;
        self.busy_text.clear();
        if self.hand_over(command) {
            self.task = Some(task);
        } else {
            self.stop_without_worker();
        }
    }

    /// For a choice made in a file dialog: a game may have been started while
    /// that was open. The worker then does this afterwards, and Play keeps
    /// showing what it is doing now.
    pub(super) fn send_or_queue(&mut self, command: Command) {
        if self.task.is_none() {
            self.send(Task::Other, command);
        } else if self.hand_over(command) {
            self.queued += 1;
        } else {
            self.stop_without_worker();
        }
    }

    pub(super) fn stop_without_worker(&mut self) {
        self.task = None;
        self.show_if_from_outside();
        self.starts.clear();
        self.outside.started.clear();
        if !self.worker_gone {
            self.worker_gone = true;
            self.error(STOPPED);
        }
    }

    pub(super) fn can_act(&self) -> bool {
        self.task.is_none() && !self.worker_gone
    }

    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            is_error: false,
            said: Instant::now(),
            until: None,
        });
    }

    pub(super) fn error(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            is_error: true,
            said: Instant::now(),
            until: None,
        });
    }

    pub(super) fn has_error(&self) -> bool {
        self.message.as_ref().is_some_and(|m| m.is_error)
    }

    /// Below an error that is there already.
    pub(super) fn add_error(&mut self, text: &str) {
        match &mut self.message {
            Some(earlier) if earlier.is_error => {
                if !earlier.text.contains(text) {
                    earlier.text += "\n";
                    earlier.text += text;
                }
            }
            _ => self.error(text),
        }
    }

    /// Also when closing leads to the tray.
    pub(super) fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The user closes the window: into the tray, if that is what they chose.
    fn close(&mut self, ctx: &egui::Context) {
        // It closes by itself in a moment, unless it is told to quit already.
        if self.is_installing() {
            self.quitting = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        let Some(tray) = &mut self.tray else { return };
        if self.quitting || !self.prefs.close_to_tray || !tray.has_icon() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if tray.show() {
            self.in_tray = true;
            // For the user Lodestone is closed.
            self.world = World::Live;
            // Who closes the window has seen it. A new one opens it again.
            self.message = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else {
            // Without an icon it could not be opened again.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// The icon is there for as long as closing leads to it, also next to an
    /// open window: it keeps its place, and shows what closing will do.
    pub(super) fn update_tray(&mut self) {
        match &mut self.tray {
            Some(tray) if self.prefs.close_to_tray => _ = tray.show(),
            Some(tray) => tray.hide(),
            None => {}
        }
    }

    pub(super) fn open_again(&mut self, ctx: &egui::Context) {
        self.in_tray = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn take_events(&mut self, ctx: &egui::Context) {
        loop {
            match self.events.try_recv() {
                Ok(event) => self.apply(ctx, event),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => return self.stop_without_worker(),
            }
        }
    }

    fn apply(&mut self, ctx: &egui::Context, event: Event) {
        match event {
            Event::AccountsChanged(accounts) => {
                let before = std::mem::replace(&mut self.accounts, accounts);
                self.forget_removed(&before);
                self.sort_accounts();
                self.offer();
            }
            Event::SettingsChanged {
                runelite_app,
                runelite_found,
                runelite_version,
                rs3_version,
                old_school_version,
            } => {
                self.runelite_app = runelite_app;
                self.runelite_found = runelite_found;
                self.runelite_version = runelite_version;
                self.rs3_version = rs3_version;
                self.old_school_version = old_school_version;
            }
            Event::Busy(text) => {
                self.download = None;
                self.busy_text = text;
            }
            Event::Progress(part) => {
                self.download = Some(Download::new(part));
            }
            // With several starts in a row, what went wrong with one stays
            // readable while the next one succeeds. A click clears it.
            Event::Info(_) if self.has_error() => {}
            Event::Info(text) => self.say(text),
            Event::Error(text) => {
                self.add_error(&text);
                if let Some(Task::Launch(_)) = self.task {
                    self.show_if_from_outside();
                }
            }
            Event::GameStarted {
                character_id,
                id,
                character,
                client,
                front,
                stop,
                log,
            } => {
                // It plays again.
                self.crashes.retain(|Crash { game, .. }| {
                    game.client != client || game.character_id != character_id
                });
                self.history.is_old = true;
                if std::mem::take(&mut self.history.follow)
                    && let Some(log) = &log
                {
                    self.history.choose(log);
                }
                self.running.push(RunningGame {
                    character_id,
                    id,
                    character,
                    client,
                    front,
                    stop,
                    stopping: false,
                    show_at: None,
                    log,
                });
                self.wear_play();
                // Quick launch is for starting the next one. A window in the
                // tray would come back to the taskbar.
                let is_home = !self.prefs.simple_view && !self.in_tray;
                // The one before it may have failed.
                let is_fine = !self.has_error();
                if self.prefs.minimise_on_launch && is_home && is_fine {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            Event::GameClosed { id, end } => {
                let closed = self.running.iter().position(|game| game.id == id);
                let closed = closed.map(|at| self.running.remove(at));
                if closed
                    .as_ref()
                    .is_some_and(|game| game.client == Client::RuneScape.name())
                {
                    self.loader.ask(Want::GameFiles);
                }
                self.forget_to_stop(id);
                if let Some(game) = closed.filter(|_| end.ending == Ending::ByItself) {
                    self.crashes.push(Crash { game, end });
                    self.outside.must_show |= self.in_tray;
                }
                self.history.is_old = true;
            }
            Event::Ahead { client, state } => self.take_ready(client, state),
            Event::Idle => self.finish_task(),
        }
    }

    fn finish_task(&mut self) {
        self.outside.may_wait = false;
        if let Some(Task::Launch(_)) = self.task.take() {
            self.forget_start();
        }
        self.download = None;
        self.busy_text.clear();
        if self.queued > 0 {
            self.queued -= 1;
            self.task = Some(Task::Other);
        } else {
            self.start_next();
        }
    }

    fn take_answers(&mut self, ctx: &egui::Context) {
        while let Some((want, got)) = self.loader.answer() {
            let picture = |got: Option<Got>, name: &str| match got {
                Some(Got::Picture(p)) => Picture::Ready(texture(ctx, name, &p)),
                _ => Picture::Failed,
            };
            match want {
                Want::News(game) => self.take_news(game, got),
                Want::Notice(game) => {
                    // Without an answer the last one stays: it says more than
                    // nothing, and the next question is minutes away.
                    if let Some(Got::Notice(notice)) = got {
                        // The same words can come back another week.
                        let closed = self.prefs.closed_notices.get(&game);
                        if closed.is_some() && closed != notice.mark(SystemTime::now()).as_ref() {
                            self.prefs.closed_notices.remove(&game);
                            self.save_preferences();
                        }
                        self.notices.insert(game, notice);
                    }
                }
                Want::Servers(game) => {
                    let servers = match got {
                        Some(Got::Servers(servers)) => servers,
                        _ => Servers::Unknown,
                    };
                    self.servers.insert(game, servers);
                    let silent = self.servers_silent.entry(game).or_default();
                    *silent = match servers {
                        Servers::Unknown => *silent + 1,
                        _ => 0,
                    };
                    if let Some(notice) = self.notices.get(&game) {
                        let restart = self.restarts.entry(game).or_default();
                        restart.saw(notice, servers, SystemTime::now());
                    }
                }
                Want::Update => {
                    self.check = if let Some(Got::Update(version)) = got {
                        self.newest = Some(version);
                        self.checked_at = Some(ctx.input(|i| i.time));
                        Check::Done
                    } else {
                        Check::Failed
                    };
                }
                Want::Picture(url) => {
                    let ready = picture(got, "news");
                    self.pictures.insert(url, ready);
                }
                Want::Preview(wall) => {
                    self.previews.insert(wall, picture(got, "preview"));
                }
                Want::God(piece) => {
                    let ready = match got {
                        Some(Got::Symbol(symbol)) => {
                            let size = [symbol.width() as usize, symbol.height() as usize];
                            let image = ColorImage::from_rgba_unmultiplied(size, symbol.as_raw());
                            let options = TextureOptions::LINEAR;
                            Picture::Ready(ctx.load_texture("symbol", image, options))
                        }
                        got => picture(got, "banner"),
                    };
                    self.god_pictures.insert(piece, ready);
                }
                Want::Starts => self.history.take_starts(got),
                Want::GameLog(file) => self.history.take_log(&file, got),
                Want::Folders(_) => {
                    if let Some(Got::Folders(there)) = got {
                        self.folders = there;
                    }
                }
                Want::GameFiles | Want::ClearGameFiles => self.take_game_files(got),
                Want::Steam | Want::SetSteam(_) => self.take_steam(&want, got),
                Want::Graphics => self.graphics.take(got),
                Want::Wall(wall) => self.take_wall(wall, picture(got, "wall")),
                Want::NewWall(path) => {
                    self.copying_wall = false;
                    if matches!(got, Some(Got::NotSaved)) {
                        self.error(
                            "Your picture couldn’t be saved — check your free disk space. \
                             Your background hasn’t changed.",
                        );
                    } else if let Picture::Ready(new) = picture(got, "wall") {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                        self.prefs.own_picture = name;
                        self.loader.ask(Want::Preview(Background::Own));
                        // Unless another one was chosen in the meantime.
                        if self.wall_wanted == Some(Background::Own) {
                            self.prefs.background = Background::Own;
                            self.wall = Some((Background::Own, new));
                        }
                        self.save_preferences();
                    } else {
                        self.error(
                            "That file couldn’t be used as an image. Choose a JPG, PNG or WebP, \
                             or a smaller one. \
                             Your background hasn’t changed.",
                        );
                    }
                    if self.wall_wanted == Some(Background::Own) {
                        self.wall_wanted = None;
                    }
                }
            }
        }
    }

    /// Nothing about a removed account stays behind, also when Lodestone was
    /// closed while it was removed.
    /// The first list may be empty because its file was damaged. Then all is
    /// kept for when the user adds those accounts again.
    fn forget_removed(&mut self, before: &[AccountEntry]) {
        let has = |list: &[AccountEntry], sub: &str| list.iter().any(|a| a.sub == sub);
        let is_first = !std::mem::replace(&mut self.has_accounts_list, true);
        let went_before = is_first && !self.accounts.is_empty();
        let accounts = &self.accounts;
        let stays = |sub: &str| has(accounts, sub) || !(went_before || has(before, sub));
        let prefs = &mut self.prefs;
        let count = |prefs: &Preferences| {
            let lists = prefs.character_order.len() + prefs.hidden_characters.len();
            let in_groups = prefs.groups.iter().map(|g| g.starts.len()).sum::<usize>();
            prefs.chosen.len() + prefs.account_order.len() + lists + in_groups
        };
        let before = count(prefs);
        prefs.chosen.retain(|_, c| stays(&c.sub));
        prefs.account_order.retain(|sub| stays(sub));
        prefs.character_order.retain(|sub, _| stays(sub));
        prefs.hidden_characters.retain(|sub, _| stays(sub));
        groups::forget(&mut prefs.groups, &mut self.group_draft, stays);
        if count(prefs) < before {
            // It can be in the line of a group that is gone.
            self.asked_to_stop = None;
            self.save_preferences();
        }
    }

    pub(super) fn take_news(&mut self, game: Game, got: Option<Got>) {
        let Some(news) = self.news.get_mut(&game) else {
            return;
        };
        match got {
            Some(Got::News(posts)) => {
                news.feed = Feed::Posts(posts);
                self.forget_old_pictures();
            }
            // Older news is better than none.
            _ if matches!(news.feed, Feed::Posts(_)) => {}
            _ => news.feed = Feed::Failed,
        }
    }

    /// Those of posts that are in no feed any more.
    fn forget_old_pictures(&mut self) {
        let feeds = self.news.values().filter_map(|news| match &news.feed {
            Feed::Posts(posts) => Some(posts),
            _ => None,
        });
        let used: Vec<_> = feeds.flatten().filter_map(|p| p.picture.as_ref()).collect();
        self.pictures.retain(|url, _| used.contains(&url));
    }

    /// Behind everything.
    pub(super) fn background(&mut self, painter: &egui::Painter, rect: Rect) {
        match (&self.wall, self.prefs.god) {
            (Some((_, wall)), _) => widgets::cover(painter, rect, wall),
            (None, Some(god)) => self.god_wall(painter, rect, god),
            (None, None) => surface::plain(painter, rect),
        }
    }

    /// The chosen background.
    pub(super) fn ask_wall(&mut self) {
        if self.prefs.background != Background::Plain && self.wall.is_none() {
            self.loader.ask(Want::Wall(self.prefs.background));
        }
    }

    fn take_wall(&mut self, wall: Background, picture: Picture) {
        let chosen = self.wall_wanted == Some(wall);
        if chosen {
            self.wall_wanted = None;
        }
        match picture {
            Picture::Ready(new) if chosen || wall == self.prefs.background => {
                self.wall = Some((wall, new));
                if chosen {
                    self.prefs.background = wall;
                    self.save_preferences();
                }
            }
            Picture::Ready(_) => {}
            _ if chosen && wall == Background::Own => {
                // The next click asks for a picture.
                self.prefs.own_picture = None;
                self.previews.remove(&Background::Own);
                self.save_preferences();
                self.error("Your picture is gone or damaged — choose it again");
            }
            _ if chosen => self.error(
                "Couldn’t load that background — check your connection. \
                 Your background hasn’t changed.",
            ),
            // Not just chosen, such as when the file is gone. The choice stays: the
            // next start tries again.
            _ => {}
        }
    }

    /// `take_wall` finishes this when the picture is there.
    pub(super) fn choose_wall(&mut self, wall: Background) {
        self.message = None;
        if wall == Background::Plain {
            self.wall_wanted = None;
            self.wall = None;
            self.prefs.background = wall;
            self.save_preferences();
            return;
        }
        self.wall_wanted = Some(wall);
        self.loader.ask(Want::Wall(wall));
    }

    pub(super) fn use_picture(&mut self, path: PathBuf) {
        self.message = None;
        self.wall_wanted = Some(Background::Own);
        self.copying_wall = true;
        self.loader.ask(Want::NewWall(path));
    }

    pub(super) fn save_preferences(&mut self) {
        if self.may_save {
            self.saver.save(self.prefs.clone());
        }
        self.offer();
    }

    /// Which picture is behind the window. `None` for the plain background.
    pub(super) fn wall_shown(&self) -> Option<Background> {
        self.wall.as_ref().map(|(name, _)| *name)
    }

    // ---- News and notices ----

    fn load_what_is_due(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let game = self.prefs.game;
        let with_news = !self.prefs.simple_view;
        let due = |asked: f64, every: f64| now - asked >= every;
        // Not `every` from now: each frame, such as for the mouse, would put it off.
        let look_again = |asked: f64, every: f64| {
            let left = (asked + every - now).max(0.0);
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        };
        match self.news.get_mut(&game) {
            None if with_news => self.load_news(ctx, game),
            Some(news) if with_news => {
                // Right after signing in to the computer there is often no
                // internet yet.
                let failed = matches!(news.feed, Feed::Failed);
                let every = if failed {
                    FAILED_NEWS_SECONDS
                } else {
                    NEWS_SECONDS
                };
                let is_due = due(news.asked_at, every);
                if is_due {
                    news.asked_at = now;
                }
                if failed {
                    look_again(news.asked_at, every);
                }
                if is_due {
                    self.loader.ask(Want::News(game));
                    self.forget_failed_pictures();
                }
            }
            _ => {}
        }
        for game in [Game::OldSchool, Game::RuneScape] {
            let on_screen = self.prefs.simple_view || game == self.prefs.game;
            if !on_screen {
                continue;
            }
            let is_unknown = self.light(game) == Light::Unknown;
            let silent = self.servers_silent.get(&game).copied().unwrap_or_default();
            let may_come = is_unknown && silent < SOON_TRIES;
            let every = if may_come || self.expects_restart(game) {
                SOON_SECONDS
            } else {
                SERVERS_SECONDS
            };
            let asked_at = self.servers_asked_at.entry(game).or_insert(-every);
            if due(*asked_at, every) {
                *asked_at = now;
                self.loader.ask(Want::Servers(game));
            }
            look_again(*asked_at, every);
        }
        if self.prefs.show_notices {
            if self.notices_asked_at.is_none_or(|t| due(t, NOTICE_SECONDS)) {
                self.notices_asked_at = Some(now);
                for game in Game::ALL {
                    self.loader.ask(Want::Notice(game));
                }
            }
            look_again(self.notices_asked_at.unwrap_or(now), NOTICE_SECONDS);
        } else {
            self.notices.clear();
            self.notices_asked_at = None;
        }
        if self.prefs.check_for_updates && !self.updated_by_system {
            // Without an answer, such as before there is internet, it asks again.
            let every = match self.check {
                Check::Done => UPDATE_SECONDS,
                _ => NOTICE_SECONDS,
            };
            if self.newest_asked_at.is_none_or(|t| due(t, every)) {
                self.check_for_update(ctx);
            }
            look_again(self.newest_asked_at.unwrap_or(now), every);
        } else {
            self.newest_asked_at = None;
        }
    }

    pub(super) fn load_news(&mut self, ctx: &egui::Context, game: Game) {
        let asked_at = ctx.input(|i| i.time);
        let feed = Feed::Loading;
        self.news.insert(game, News { feed, asked_at });
        self.loader.ask(Want::News(game));
        self.forget_failed_pictures();
    }

    /// They get another chance.
    fn forget_failed_pictures(&mut self) {
        self.pictures
            .retain(|_, picture| !matches!(picture, Picture::Failed));
    }

    pub(super) fn check_for_update(&mut self, ctx: &egui::Context) {
        self.newest_asked_at = Some(ctx.input(|i| i.time));
        self.check = Check::Running;
        self.loader.ask(Want::Update);
    }

    /// What someone who switched the check off asked for once gets old.
    pub(super) fn forget_update(&mut self) {
        if !self.prefs.check_for_updates {
            self.newest = None;
            self.check = Check::NotYet;
            self.check_clicked_at = None;
        }
    }

    pub(super) fn newer(&self) -> Option<Version> {
        self.newest.filter(|v| *v > Version::this())
    }

    /// A newer Lodestone that the user hasn't closed the notice of.
    pub(super) fn update(&self) -> Option<Version> {
        let is_closed = |v: &Version| self.prefs.closed_update == Some(v.to_string());
        // Its notice stays until it is done, also when it was started in About.
        if let Some(updating) = &self.updating {
            return Some(updating.version);
        }
        self.newer()
            .filter(|v| self.prefs.check_for_updates && !is_closed(v))
    }

    /// Whether the work in this notice of the game was seen to be over.
    pub(super) fn is_restarted(&self, game: Game, notice: &Notice) -> bool {
        self.restarts
            .get(&game)
            .is_some_and(|restart| restart.is_over(notice))
    }

    fn expects_restart(&self, game: Game) -> bool {
        self.notices.get(&game).is_some_and(|notice| {
            notice.is_near(SystemTime::now()) && !self.is_restarted(game, notice)
        })
    }

    pub(super) fn show_game(&mut self, client: &str, front: &Front) {
        if !front.show() {
            self.say(format!("{client} has no window yet"));
        }
    }

    /// What to say about the games on screen: that of the tab, or those that
    /// the user wants in Quick launch.
    pub(super) fn notices(&self) -> Vec<(Game, String)> {
        let now = SystemTime::now();
        self.notices
            .iter()
            .filter(|(game, _)| {
                if self.prefs.simple_view {
                    !self.prefs.not_in_simple_view.contains(game)
                } else {
                    **game == self.prefs.game
                }
            })
            .filter(|(game, notice)| !self.is_restarted(**game, notice))
            .filter(|(game, notice)| {
                let closed = self.prefs.closed_notices.get(game);
                closed.is_none() || closed != notice.mark(now).as_ref()
            })
            .filter_map(|(game, notice)| Some((*game, notice.text(now)?.to_owned())))
            .collect()
    }

    // ---- Playing ----

    /// The account and character that this tab plays with. Without an earlier
    /// choice that still exists: the first that can play.
    pub(super) fn current(&self) -> Option<(&AccountEntry, Option<&Character>)> {
        self.current_for(self.prefs.game)
    }

    /// Without a choice Play starts the first character. That one stays when
    /// another becomes the first.
    pub(super) fn keep_choices(&mut self) {
        for game in [Game::OldSchool, Game::RuneScape] {
            if let Some((account, Some(character))) = self.current_for(game) {
                let chosen = Chosen {
                    sub: account.sub.clone(),
                    character_id: character.account_id.clone(),
                };
                self.prefs.chosen.insert(game, chosen);
            }
        }
    }

    /// Without the hidden characters, and without the accounts of which all
    /// are hidden.
    pub(super) fn shown_accounts(&self) -> Vec<AccountEntry> {
        let shown = self.accounts.iter().filter(|a| !self.is_hidden(a));
        let shown = shown.cloned().map(|mut account| {
            let sub = &account.sub;
            let is_shown = |c: &Character| !self.prefs.is_hidden(sub, &c.account_id);
            account.characters.retain(is_shown);
            account
        });
        shown.collect()
    }

    fn is_hidden(&self, account: &AccountEntry) -> bool {
        let is_hidden = |c: &Character| self.prefs.is_hidden(&account.sub, &c.account_id);
        !account.characters.is_empty() && account.characters.iter().all(is_hidden)
    }

    pub(super) fn is_all_hidden(&self) -> bool {
        !self.accounts.is_empty() && self.accounts.iter().all(|a| self.is_hidden(a))
    }

    fn current_for(&self, game: Game) -> Option<(&AccountEntry, Option<&Character>)> {
        let chosen = self.prefs.chosen.get(&game);
        let shown = || self.accounts.iter().filter(|a| !self.is_hidden(a));
        let account = chosen
            .and_then(|c| shown().find(|a| a.sub == c.sub))
            .or_else(|| shown().find(|a| !a.needs_sign_in && !a.characters.is_empty()))
            .or_else(|| shown().next())
            .or_else(|| self.accounts.first())?;
        let is_shown = |c: &&Character| !self.prefs.is_hidden(&account.sub, &c.account_id);
        let mut characters = account.characters.iter().filter(is_shown);
        let same =
            |c: &&Character| chosen.is_some_and(|chosen| c.account_id == chosen.character_id);
        let character = characters.clone().find(same).or_else(|| characters.next());
        Some((account, character))
    }

    pub(super) fn choose_character(&mut self, sub: String, character_id: String) {
        let chosen = Chosen { sub, character_id };
        self.prefs.chosen.insert(self.prefs.game, chosen);
        self.save_preferences();
    }

    pub(super) fn play(&self) -> Play {
        if self.prefs.game == Game::Dragonwilds {
            return Play::InSteam;
        }
        match self.current() {
            None => Play::SignIn,
            Some((account, _)) if account.needs_sign_in => Play::SignInAgain(account.sub.clone()),
            Some((account, Some(character))) => Play::Start {
                sub: account.sub.clone(),
                character_id: character.account_id.clone(),
            },
            Some((_, None)) => Play::NoCharacter,
        }
    }

    pub(super) fn do_play(&mut self, ctx: &egui::Context) {
        let game = self.prefs.game;
        match self.play() {
            Play::InSteam => self.open_dragonwilds(ctx),
            Play::SignIn => self.send(Task::Other, Command::AddAccount),
            Play::SignInAgain(sub) => self.send(Task::Other, Command::ReSignIn { sub }),
            Play::NoCharacter => {}
            Play::Start { sub, character_id } => self.start(Start {
                client: self.prefs.client(game),
                sub,
                character_id,
                // Only RuneScape has the choice.
                world: match game {
                    Game::RuneScape => self.world,
                    _ => World::Live,
                },
            }),
        }
    }

    /// A game has started.
    fn wear_play(&mut self) {
        // The Play of the other theme never wears.
        if self.prefs.theme != Theme::RuneScape {
            return;
        }
        let before = self.prefs.play_button.clone();
        self.prefs.play_button.click((self.today)());
        if self.prefs.play_button != before {
            self.save_preferences();
        }
    }

    pub(super) fn open_dragonwilds(&mut self, ctx: &egui::Context) {
        self.say("Opening Dragonwilds in Steam…");
        self.wear_play();
        self.open(
            ctx,
            DRAGONWILDS_IN_STEAM,
            "Couldn’t open Steam — check that it is installed",
        );
    }

    /// Several can be asked for in a row; they start one after another.
    pub(super) fn can_start(&self) -> bool {
        self.can_act() || matches!(self.task, Some(Task::Launch(_)))
    }

    pub(super) fn start_state(&self, start: &Start) -> StartState {
        match self.starts.iter().position(|s| s.is_same_game(start)) {
            None => StartState::Ready,
            Some(0) if self.task == Some(Task::Launch(start.client.game())) => {
                StartState::Starting(self.progress())
            }
            Some(_) => StartState::Waiting,
        }
    }

    pub(super) fn is_queued(&self, start: &Start) -> bool {
        self.start_state(start) != StartState::Ready
    }

    pub(super) fn start(&mut self, start: Start) {
        self.start_all([start]);
    }

    /// One after the other.
    pub(super) fn start_all(&mut self, starts: impl IntoIterator<Item = Start>) {
        if !self.can_start() {
            return;
        }
        // Who clicks has seen it.
        self.message = None;
        self.queue(starts);
    }

    /// As `start_all`, for who may not have seen the window.
    pub(super) fn queue(&mut self, starts: impl IntoIterator<Item = Start>) {
        for start in starts {
            if !self.is_queued(&start) {
                self.starts.push_back(start);
            }
        }
        if self.task.is_none() {
            self.start_next();
        }
    }

    /// The first one started, or can't.
    fn forget_start(&mut self) {
        let gone = self.starts.pop_front();
        let started = &mut self.outside.started;
        started.retain(|start| !gone.as_ref().is_some_and(|gone| gone.is_same_game(start)));
    }

    /// Leaves the message alone: it may say why the one before it failed.
    fn start_next(&mut self) {
        let Some(start) = self.starts.front() else {
            return;
        };
        let (sub, character_id) = (start.sub.clone(), start.character_id.clone());
        let (client, world) = (start.client, start.world);
        // Only checked ones are saved, but the file can be changed by hand.
        let wrapper = match Wrapper::parse_for(client, self.launch_command(client)) {
            Ok(wrapper) => wrapper.on(self.prefs.graphics(client)),
            Err(e) => {
                self.show_if_from_outside();
                self.forget_start();
                self.add_error(&format!(
                    "The launch command in Settings can’t be used: {e}"
                ));
                return self.start_next();
            }
        };
        self.task = Some(Task::Launch(client.game()));
        let command = match client {
            Client::RuneLite => Command::LaunchRuneLite {
                sub,
                character_id,
                jar: self.own_jar().map(PathBuf::from),
                wrapper,
            },
            Client::Hdos => Command::LaunchHdos {
                sub,
                character_id,
                wrapper,
            },
            Client::OldSchool => Command::LaunchOldSchool {
                sub,
                character_id,
                wrapper,
            },
            Client::RuneScape => Command::LaunchRs3 {
                sub,
                character_id,
                world,
                wrapper,
            },
        };
        if !self.hand_over(command) {
            self.stop_without_worker();
        }
    }

    /// `false` when there is no worker any more.
    fn hand_over(&mut self, command: Command) -> bool {
        self.make_room(&command);
        self.commands.send(command).is_ok()
    }

    pub(super) fn starts_by_itself(&mut self) -> bool {
        let startup = &self.startup;
        *self.starts_by_itself.get_or_insert_with(|| startup.is_on())
    }

    pub(super) fn set_starts_by_itself(&mut self, on: bool) {
        if let Err(e) = self.startup.set(on) {
            self.error(format!(
                "Couldn’t change whether Lodestone starts by itself: {e}"
            ));
        }
        self.starts_by_itself = None;
    }

    pub(super) fn launch_command(&self, client: Client) -> &str {
        let saved = self.prefs.launch_commands.get(&client);
        saved.map_or("", String::as_str)
    }

    /// The jar that is started instead of the official RuneLite.
    pub(super) fn own_jar(&self) -> Option<&Path> {
        let jar = self.prefs.runelite_jar.as_deref();
        jar.filter(|_| !platform::CHOOSES_RUNELITE)
    }

    /// Also of the field that is being written in: when the window goes, that
    /// one never loses the keyboard.
    pub(super) fn save_launch_commands(&mut self) {
        for client in Client::ALL {
            self.save_launch_command(client);
        }
    }

    /// Keeps what was written when it can be used. Otherwise the last one
    /// stays in use, and the draft says what is wrong with it.
    pub(super) fn save_launch_command(&mut self, client: Client) {
        let Some(draft) = self.drafts.get_mut(&client) else {
            return;
        };
        draft.error = Wrapper::parse_for(client, &draft.text).err();
        if draft.error.is_some() {
            return;
        }
        let text = draft.text.trim().to_owned();
        self.drafts.remove(&client);
        if text == self.launch_command(client) {
            return;
        }
        if text.is_empty() {
            self.prefs.launch_commands.remove(&client);
        } else {
            self.prefs.launch_commands.insert(client, text);
        }
        self.save_preferences();
    }

    // ---- Things outside the window ----

    /// Opens a web address in the user's browser.
    pub(super) fn browse(&mut self, ctx: &egui::Context, address: &str) {
        self.open(ctx, address, "Couldn’t open your browser");
    }

    /// Can take a moment, so not on the window's own thread.
    pub(super) fn open(&mut self, ctx: &egui::Context, address: &str, failure: &'static str) {
        let (sender, receiver) = channel();
        self.opening.push(receiver);
        let (open, address, ctx) = (self.open_address.clone(), address.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let started = Instant::now();
            // On Linux this can last as long as the program that it opens; how
            // that one ends is no concern of ours.
            if let Err(e) = open(&address)
                && started.elapsed() < OPENING
            {
                crate::log::note("opening another program", &e);
                let _ = sender.send(failure.to_owned());
            }
            drop(sender);
            ctx.request_repaint();
        });
    }

    fn take_failures(&mut self) {
        let mut failed = None;
        self.opening.retain(|opening| match opening.try_recv() {
            Ok(text) => {
                failed = Some(text);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
        if let Some(text) = failed {
            self.error(text);
        }
    }

    pub(super) fn is_picking(&self) -> bool {
        self.picking.is_some()
    }

    /// Opens the file dialog without making this window wait for it, or the
    /// system would say that Lodestone doesn't respond.
    fn open_file_dialog(&mut self, pick: Pick, frame: &eframe::Frame, ctx: &egui::Context) {
        // macOS wants the dialog created on the main thread, which is this one.
        let dialog = rfd::AsyncFileDialog::new().set_parent(frame);
        let choice: Pin<Box<dyn Future<Output = _> + Send>> = match &pick {
            Pick::RuneLiteApp => Box::pin(
                dialog
                    .set_title("Choose RuneLite.app")
                    .set_directory("/Applications")
                    .add_filter("Application", &["app"])
                    .pick_file(),
            ),
            Pick::RuneLiteJar => Box::pin(
                dialog
                    .set_title("Choose your own RuneLite jar")
                    .add_filter("Java programs", &["jar"])
                    .pick_file(),
            ),
            Pick::Wall => Box::pin(
                dialog
                    .set_title("Choose a background")
                    .add_filter("Pictures", &["jpg", "jpeg", "png", "webp"])
                    .pick_file(),
            ),
        };
        let (sender, receiver) = channel();
        self.picking = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(chosen) = pollster::block_on(choice) {
                let _ = sender.send(Picked(pick, chosen.path().to_owned()));
            }
            drop(sender);
            ctx.request_repaint();
        });
    }

    fn take_choice(&mut self) {
        let picked = match self.picking.as_ref().map(Receiver::try_recv) {
            Some(Ok(picked)) => picked,
            Some(Err(TryRecvError::Disconnected)) => {
                self.picking = None;
                return;
            }
            Some(Err(TryRecvError::Empty)) | None => return,
        };
        self.picking = None;
        match picked {
            Picked(Pick::RuneLiteApp, path) => {
                let path = Some(path);
                self.send_or_queue(Command::SetRuneLiteApp { path });
            }
            Picked(Pick::RuneLiteJar, path) => {
                self.prefs.runelite_jar = Some(path);
                self.save_preferences();
            }
            Picked(Pick::Wall, path) => {
                self.use_picture(path);
            }
        }
    }

    // ---- Drawing ----

    /// Once, when the window with its title and the taskbar wouldn't fit.
    fn fill_small_screen(&mut self, ctx: &egui::Context) {
        if self.placed || self.prefs.simple_view {
            return;
        }
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
            self.placed = true;
            if screen.x < START_SIZE.x || screen.y < START_SIZE.y + 90.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
    }

    pub(super) fn switch_view(&mut self, ctx: &egui::Context) {
        egui::Popup::close_all(ctx);
        self.prefs.simple_view ^= true;
        // The other view has other places for it.
        self.asked_to_stop = None;
        self.save_preferences();
        let (size, is_large) = ctx.input(|i| {
            let window = i.viewport();
            let is_large = window.maximized == Some(true) || window.fullscreen == Some(true);
            (i.content_rect().size(), is_large)
        });
        if is_large {
            return;
        }
        let size = if self.prefs.simple_view {
            self.full_size = Some(size);
            SIMPLE_SIZE
        } else {
            // Also for a window that started in Quick launch.
            self.placed = false;
            self.full_size.unwrap_or(START_SIZE)
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
    }

    /// Everything except what needs the real window behind it.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.take_answers(&ctx);
        self.take_choice();
        self.take_failures();
        self.load_what_is_due(&ctx);
        self.follow_wear(&ctx);
        self.follow_download(&ctx);
        self.drop_god_pieces();

        let window = ui.max_rect();
        limit_zoom(&ctx, window.size());
        let wide = window.width() > WIDE;
        let bar = window.with_max_y(window.top() + super::top_bar::HEIGHT);
        self.top_bar(ui, bar);
        let mut body = window.with_min_y(bar.bottom());
        body.min.y += self.notice_bar(ui, body);
        let is_first = body.top() == bar.bottom();
        body.min.y += self.update_bar(ui, body, is_first);
        let top = body.top();
        let side = if wide { 310.0 } else { 270.0 };
        let (left, right) = body.split_left_right_at_x(body.right() - side);
        self.background(ui.painter(), body);
        self.bottom = 0.0;
        if self.prefs.simple_view {
            if self.pad.is_used {
                self.bottom = pad::BAR;
            }
            let (body, bar) = body.split_top_bottom_at_y(body.bottom() - self.bottom);
            region(ui, "simple", body, |ui| self.simple_view(ui));
            if self.pad.is_used {
                region(ui, "gamepad", bar, |ui| self.gamepad_bar(ui, bar));
            }
        } else {
            // The play panel comes first for the keyboard and screen readers.
            region(ui, "play", right, |ui| self.play_panel(ui));
            region(ui, "news", left, |ui| self.news(ui, wide));
        }
        // In a narrow window the tabs reach the middle.
        if wide || self.prefs.simple_view {
            self.ornament(ui, bar, body.top() == bar.bottom());
        }

        self.dialogs(&ctx);
        self.messages(&ctx);
        self.look_for_changes(&ctx, top);
        surface::shadows(&ctx);
    }

    /// Brings the look of Play to how worn it is.
    fn follow_wear(&mut self, ctx: &egui::Context) {
        let wear = self.prefs.play_button.wear();
        if self.less_motion.load(Ordering::Relaxed) {
            self.wearing.shown = wear;
        } else if self
            .wearing
            .follow(wear, ctx.input(|i| i.stable_dt).min(0.1))
        {
            ctx.request_repaint();
        }
    }

    pub(super) fn progress(&self) -> Option<f32> {
        self.download.as_ref().map(|download| download.part)
    }

    /// Lets the banner come down with the download of a game that starts.
    fn follow_download(&mut self, ctx: &egui::Context) {
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.1)));
        let is_start = matches!(self.task, Some(Task::Launch(_)));
        let mut download = self.download.as_mut().filter(|_| is_start);
        if let Some(next) = download.as_mut().and_then(|d| d.look(now)) {
            ctx.request_repaint_after(next);
        }
        let part = download.map(|download| download.part);
        if self.less_motion.load(Ordering::Relaxed) {
            self.unrolling = Unrolling::HANGS;
        } else if self.prefs.god.is_none() || self.prefs.simple_view {
            // Nobody sees it. When Home opens it is where it has to be.
            self.unrolling = Unrolling::at(part);
        } else if self.unrolling.follow(part, dt) {
            ctx.request_repaint();
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.show_stopping(ctx);
        match self.dialog.take() {
            Some(Dialog::Settings(page)) => self.settings_dialog(ctx, page),
            Some(Dialog::WhatHappened) => self.what_happened(ctx),
            Some(Dialog::Group) => self.group_dialog(ctx),
            Some(Dialog::Account { sub, removing }) => self.account_dialog(ctx, sub, removing),
            None => {
                if ctx.memory(|m| m.top_modal_layer()).is_none()
                    && let Some(id) = self.opened_from.take()
                {
                    ctx.memory_mut(|m| m.request_focus(id));
                }
            }
        }
        // The window behind a dialog takes no clicks or keys until one frame
        // after it closed.
        if self.dialog.is_none() && ctx.memory(|m| m.top_modal_layer()).is_some() {
            ctx.request_repaint();
        }
    }

    /// `clicked` opened it; `back` gets the keyboard afterwards.
    pub(super) fn open_dialog(&mut self, dialog: Dialog, clicked: &egui::Response, back: Id) {
        self.open_dialog_from(dialog, clicked.has_focus().then_some(back));
    }

    /// `back` is there when it was opened without the mouse.
    pub(super) fn open_dialog_from(&mut self, dialog: Dialog, back: Option<Id>) {
        self.focus_dialog = back.is_some();
        self.opened_from = back;
        match dialog {
            Dialog::Settings(_) => {
                self.loader.ask(Want::Folders(settings::folders()));
                self.loader.ask(Want::GameFiles);
                self.loader.ask(Want::Steam);
                self.graphics.is_old = true;
            }
            Dialog::WhatHappened => self.history.is_old = true,
            Dialog::Account { .. } | Dialog::Group => {}
        }
        self.dialog = Some(dialog);
    }

    pub(super) fn message_seconds(ctx: &egui::Context, message: &mut Message) -> f64 {
        let now = ctx.input(|i| i.time);
        // Since it was said, also when a game covered or minimised the window.
        let left = MESSAGE_SECONDS - message.said.elapsed().as_secs_f64();
        *message.until.get_or_insert(now + left) - now
    }
}

impl eframe::App for LodestoneApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.drop_typed_presses(ctx, input);
    }

    /// Also runs while the window is hidden, when nothing is drawn.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Before the events: a game that started counts for the new week.
        if self.prefs.play_button.renew((self.today)()) {
            self.save_preferences();
        }
        // Here, so that games that wait for their turn also start then.
        self.take_events(ctx);
        if self.saver.take_failure() {
            self.error("Couldn’t save your last choice — check your free disk space");
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_launch_commands();
            self.close(ctx);
        }
        while let Some(asked) = self.tray.as_mut().and_then(|tray| tray.asked()) {
            match asked {
                Asked::Open => self.open_again(ctx),
                Asked::Quit => self.quit(ctx),
                Asked::Start(wishes) => self.outside.wishes.push_back(wishes),
            }
        }
        self.fulfil_wishes(ctx);
        self.take_made();
        // Nobody would see it there.
        let is_unseen = self.in_tray && self.has_error();
        if std::mem::take(&mut self.outside.must_show) || is_unseen {
            self.open_again(ctx);
        }
        self.continue_update(ctx);
        self.follow_gamepad(ctx);
    }

    fn on_exit(&mut self) {
        // Cmd-Q on a Mac comes straight here.
        self.save_launch_commands();
        self.saver.finish(FINISHING);
        self.finish_install(FINISHING);
        // A Lodestone that is started from now on opens its own window.
        self.tray = None;
        // The worker ends when nobody can send it anything.
        self.commands = channel().0;
        // Elsewhere the window closes first.
        if platform::QUITS_AT_ONCE
            && let Some(worker) = self.finish.take()
        {
            worker.wait(FINISHING);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // The system doesn't say that the window is hidden.
        if self.in_tray {
            return;
        }
        self.fill_small_screen(ui.ctx());
        self.draw(ui);
        if let Some(pick) = self.pick.take() {
            let ctx = ui.ctx().clone();
            self.open_file_dialog(pick, frame, &ctx);
        }
    }
}

/// Ctrl and + make everything larger, but only as far as the parts still fit.
fn limit_zoom(ctx: &egui::Context, window: Vec2) {
    let zoom = ctx.zoom_factor();
    let most = (window * zoom / SMALLEST).min_elem().max(1.0);
    if zoom > most {
        ctx.set_zoom_factor(most);
    }
}

/// Draws a part of the window that can't draw outside `rect`.
fn region(ui: &mut egui::Ui, name: &str, rect: Rect, draw: impl FnOnce(&mut egui::Ui)) {
    ui.scope_builder(UiBuilder::new().id_salt(name).max_rect(rect), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        draw(ui);
    });
}

fn texture(ctx: &egui::Context, name: &str, picture: &RgbImage) -> TextureHandle {
    let size = [picture.width() as usize, picture.height() as usize];
    let image = ColorImage::from_rgb(size, picture.as_raw());
    ctx.load_texture(name, image, TextureOptions::LINEAR)
}

/// The game's own time, such as "09:05 UTC", and how long it stays right.
pub(super) fn utc_clock() -> (String, Duration) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let minutes = now.as_secs() / 60;
    let text = format!("{:02}:{:02} UTC", minutes / 60 % 24, minutes % 60);
    (text, Duration::from_secs(60 - now.as_secs() % 60))
}

/// Shown instead of the launcher when it is already running.
pub struct AlreadyOpen {
    /// It was a shortcut that couldn't be passed on.
    is_shortcut: bool,
}

impl AlreadyOpen {
    pub const SIZE: [f32; 2] = [340.0, 160.0];

    pub fn new(cc: &eframe::CreationContext<'_>, is_shortcut: bool) -> Self {
        theme::apply(&cc.egui_ctx, &Preferences::default());
        Self { is_shortcut }
    }
}

impl eframe::App for AlreadyOpen {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::now().card).inner_margin(18))
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Lodestone is already open").font(theme::bold(18.0)));
                ui.label(match self.is_shortcut {
                    true => {
                        "It didn’t hear your shortcut. Switch to its window, and press Play there."
                    }
                    false => {
                        "Switch to its window. If you just closed it, try again in a few seconds."
                    }
                });
                ui.add_space(8.0);
                let close = widgets::button(ui, "Close", "Close");
                if close.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
    }
}
