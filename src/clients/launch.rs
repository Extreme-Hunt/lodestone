//! What every game launch shares: who logs in, a clean environment, and
//! starting the process on its own. What is started, and how it is checked
//! first, is per system in `platform`.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crate::clients::game_log::GameLog;
use crate::clients::hdos::HdosError;
use crate::clients::runelite::RuneLiteError;
use crate::clients::wrapper::Wrapper;
use crate::platform;
use crate::secret::Secret;
use crate::verify::VerifyError;

/// Variables that can inject code or options into Java or RuneLite, on every
/// system. `platform::is_injection_var` adds the ones for one system.
const INJECTION_VARS: [&str; 5] = [
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "JAVA_OPTIONS",
    "CLASSPATH",
];

/// Whole families that are ours to set (`JX_`) or that RuneLite's launcher
/// takes options from (`RUNELITE_ARGS`, `RUNELITE_VMARGS`).
const REMOVED_PREFIXES: [&str; 2] = ["JX_", "RUNELITE_"];

/// Everything the game needs to log in as one character.
pub struct LaunchIdentity {
    pub session_id: Secret,
    pub character_id: String,
    pub display_name: String,
}

impl fmt::Debug for LaunchIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LaunchIdentity")
            .field("session_id", &self.session_id)
            .field("character_id", &self.character_id)
            .field("display_name", &self.display_name)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("The chosen RuneLite.app is not valid")]
    InvalidRuneLiteOverride,
    #[error(transparent)]
    RuneLite(#[from] RuneLiteError),
    #[error(transparent)]
    Hdos(#[from] HdosError),
    #[error("RuneScape is not installed")]
    Rs3NotInstalled,
    #[error("The official Old School client is not installed")]
    OldSchoolNotInstalled,
    #[error(
        "The official client is made for Intel Macs and needs Apple’s Rosetta. Install that with this command in Terminal: softwareupdate --install-rosetta"
    )]
    NeedsRosetta,
    #[error("verification failed: {0}")]
    Verify(#[from] VerifyError),
    #[error(
        "{0} was changed while it runs, so it can’t be checked — close that client first and try again"
    )]
    CopyInUse(&'static str),
    #[error("couldn’t make this character’s copy of the game — check your free disk space ({0})")]
    Copy(std::io::Error),
    #[error("could not start the game: {0}")]
    Spawn(String),
}

/// A command with a scrubbed environment, for what needs no login.
pub fn clean_command(exe: impl AsRef<OsStr>) -> Command {
    clean_command_with(exe, std::env::vars_os().map(|(name, _)| name))
}

/// The same with our `JX_*` variables.
pub fn base_command(exe: impl AsRef<OsStr>, id: &LaunchIdentity) -> Command {
    base_command_with(exe, id, std::env::vars_os().map(|(name, _)| name))
}

/// `base_command` with the parent's variable names injected, so tests can
/// supply hostile ones without mutating the process environment.
fn base_command_with(
    exe: impl AsRef<OsStr>,
    id: &LaunchIdentity,
    parent_env_names: impl IntoIterator<Item = OsString>,
) -> Command {
    let mut cmd = clean_command_with(exe, parent_env_names);
    cmd.env("JX_SESSION_ID", id.session_id.expose());
    cmd.env("JX_CHARACTER_ID", &id.character_id);
    cmd.env("JX_DISPLAY_NAME", &id.display_name);
    cmd
}

fn clean_command_with(
    exe: impl AsRef<OsStr>,
    parent_env_names: impl IntoIterator<Item = OsString>,
) -> Command {
    let mut cmd = Command::new(exe);
    for name in INJECTION_VARS {
        cmd.env_remove(name);
    }
    for name in parent_env_names {
        // Windows ignores case in variable names, so compare in one case.
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if REMOVED_PREFIXES.iter().any(|p| upper.starts_with(p))
            || platform::is_injection_var(&upper)
        {
            cmd.env_remove(&name);
        }
    }
    cmd
}

const FAMILY_CHECK: Duration = Duration::from_secs(1);
/// Long enough for a launcher that first updates itself.
const LAUNCHER_AT_MOST: Duration = Duration::from_secs(5 * 60);
/// How long a game may take to close after it was asked to. RuneLite takes up
/// to 10 seconds to save.
const CLOSES_WITHIN: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// The same after the system told it to end.
const ENDS_WITHIN: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
const STOP_CHECK: Duration = Duration::from_millis(100);
const LOG_CHECK: Duration = Duration::from_secs(30);

/// What the user wants around a game, and where what it prints goes.
#[derive(Clone, Copy)]
pub struct Way<'a> {
    pub wrapper: &'a Wrapper,
    pub log: Option<&'a GameLog>,
}

impl Way<'_> {
    pub const PLAIN: Self = Self {
        wrapper: &Wrapper::NONE,
        log: None,
    };

    pub fn start(&self, game: Command) -> Result<Running, LaunchError> {
        self.start_then(game, LAUNCHER_AT_MOST, || {})
    }

    /// See `spawn_detached_then`.
    pub fn start_then(
        &self,
        game: Command,
        launcher_at_most: Duration,
        then: impl FnOnce() + Send + 'static,
    ) -> Result<Running, LaunchError> {
        spawn_detached_then(self.wrapper.around(game), self.log, launcher_at_most, then)
    }
}

/// Brings the window of a started game to the front.
#[derive(Clone)]
pub struct Front(Arc<dyn Fn() -> bool + Send + Sync>);

impl Front {
    pub fn new(show: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(show))
    }

    /// Whether there was a window.
    pub fn show(&self) -> bool {
        (self.0)()
    }
}

/// Ends a started game.
#[derive(Clone)]
pub struct Stop(Arc<dyn Fn() + Send + Sync>);

impl Stop {
    pub fn new(stop: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(stop))
    }

    /// Returns at once. The game gets some time to close by itself.
    pub fn stop(&self) {
        (self.0)();
    }
}

impl std::fmt::Debug for Front {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Front")
    }
}

impl std::fmt::Debug for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Stop")
    }
}

/// The game it belongs to already has a number.
impl PartialEq for Front {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The same.
impl PartialEq for Stop {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// How a game ended.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ended {
    /// The start.
    pub after: Duration,
    /// By `Stop`.
    pub stopped: bool,
    pub failure: Option<Failure>,
}

/// The program that was started ended with an error.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub status: String,
    /// The system ended it for a fault, which never happens on purpose.
    pub is_crash: bool,
}

/// A started game.
pub struct Running {
    end: Receiver<Ended>,
    pub front: Option<Front>,
    pub stop: Stop,
}

impl Running {
    /// Waits until the program that was started, and all that it started,
    /// ended. Does `meanwhile` now and then.
    pub fn wait(self, meanwhile: impl Fn()) -> Ended {
        loop {
            match self.end.recv_timeout(LOG_CHECK) {
                Ok(ended) => return ended,
                Err(RecvTimeoutError::Timeout) => meanwhile(),
                Err(RecvTimeoutError::Disconnected) => return Ended::default(),
            }
        }
    }

    #[cfg(test)]
    pub fn fake() -> (Sender<Ended>, Self) {
        let (end, running) = channel();
        let running = Self {
            end: running,
            front: None,
            stop: Stop::new(|| {}),
        };
        (end, running)
    }
}

/// Start the child on its own, detached from our stdio, so it keeps running
/// when Lodestone closes.
pub fn spawn_detached(cmd: Command) -> Result<Running, LaunchError> {
    spawn_detached_then(cmd, None, LAUNCHER_AT_MOST, || {})
}

/// The same. A program that ends within `launcher_at_most` is a launcher, whose
/// game goes on. `then` is done when the program itself ends. It is dropped
/// when the start fails.
fn spawn_detached_then(
    mut cmd: Command,
    log: Option<&GameLog>,
    launcher_at_most: Duration,
    then: impl FnOnce() + Send + 'static,
) -> Result<Running, LaunchError> {
    platform::detach(&mut cmd);
    // A game starts without a log too.
    let output = log.and_then(|log| {
        let output = log.output();
        output
            .map_err(|e| crate::log::note("opening the log of a game", &e))
            .ok()
    });
    let (out, errors) = match output {
        Some((out, errors)) => (out.into(), errors.into()),
        None => (Stdio::null(), Stdio::null()),
    };
    cmd.stdin(Stdio::null()).stdout(out).stderr(errors);
    let mut child = cmd
        .spawn()
        .map_err(|e| LaunchError::Spawn(e.kind().to_string()))?;
    let (end, running) = channel();
    let family = Arc::new(platform::Family::of(&child));
    let front = platform::CAN_SHOW.then(|| {
        let family = family.clone();
        Front::new(move || platform::show(&family))
    });
    let state = Arc::new(State::default());
    let stop = {
        let (family, state) = (family.clone(), state.clone());
        Stop::new(move || stop(&family, &state))
    };
    let started = Instant::now();
    std::thread::spawn(move || {
        // Reap it when it exits so it does not linger as a zombie.
        let status = child.wait();
        then();
        let is_stopped = || state.stopped.load(Ordering::Relaxed);
        // RuneLite's launcher ends once it has started the game itself. What is
        // left after a longer time is something else, such as a browser that
        // was opened from the game.
        let was_launcher = started.elapsed() < launcher_at_most;
        // A game that must stop has to be gone, whenever its launcher ended.
        while if is_stopped() {
            family.is_playing()
        } else {
            was_launcher && family.is_running()
        } {
            std::thread::sleep(FAMILY_CHECK);
        }
        state.ended.store(true, Ordering::Relaxed);
        let failure = status.ok().filter(|s| !s.success()).map(|status| Failure {
            status: status.to_string(),
            is_crash: platform::is_crash(&status),
        });
        let _ = end.send(Ended {
            after: started.elapsed(),
            stopped: is_stopped(),
            failure,
        });
    });
    Ok(Running {
        end: running,
        front,
        stop,
    })
}

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    /// From then on its numbers may belong to other programs.
    ended: AtomicBool,
}

fn stop(family: &Arc<platform::Family>, state: &Arc<State>) {
    if state.stopped.swap(true, Ordering::Relaxed) {
        return;
    }
    let (family, state) = (family.clone(), state.clone());
    std::thread::spawn(move || {
        let has_ended = |within: Duration| {
            let asked = Instant::now();
            while !state.ended.load(Ordering::Relaxed) {
                if asked.elapsed() >= within {
                    return false;
                }
                std::thread::sleep(STOP_CHECK);
            }
            true
        };
        if has_ended(Duration::ZERO) {
            return;
        }
        family.close();
        if !has_ended(CLOSES_WITHIN) {
            family.end();
        }
        if !has_ended(ENDS_WITHIN) {
            family.kill();
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn id() -> LaunchIdentity {
        LaunchIdentity {
            session_id: Secret::new("sess-123"),
            character_id: "char-9".into(),
            display_name: "Lone Pine".into(),
        }
    }

    /// `None`: untouched. `Some(None)`: removed. `Some(Some(v))`: set to `v`.
    pub fn env_of(cmd: &Command, key: &str) -> Option<Option<OsString>> {
        cmd.get_envs()
            .find(|(k, _)| *k == OsStr::new(key))
            .map(|(_, v)| v.map(|v| v.to_os_string()))
    }

    #[test]
    fn injection_vars_are_always_removed() {
        let cmd = base_command_with("/a", &id(), []);
        // Named literally so shrinking or mistyping the list is caught.
        for name in [
            "JAVA_TOOL_OPTIONS",
            "_JAVA_OPTIONS",
            "JDK_JAVA_OPTIONS",
            "JAVA_OPTIONS",
            "CLASSPATH",
        ] {
            assert_eq!(env_of(&cmd, name), Some(None), "{name}");
        }
    }

    #[test]
    fn inherited_jx_and_runelite_vars_are_removed_and_ours_win() {
        let parent = [
            "JX_STALE",
            "JX_SESSION_ID",
            "JX_CHARACTER_ID",
            "JX_DISPLAY_NAME",
            "RUNELITE_ARGS",
            "RUNELITE_VMARGS",
            "PATH",
        ]
        .map(OsString::from);
        let cmd = base_command_with("/a", &id(), parent);
        for gone in ["JX_STALE", "RUNELITE_ARGS", "RUNELITE_VMARGS"] {
            assert_eq!(env_of(&cmd, gone), Some(None), "{gone}");
        }
        // The parent's JX_* are scrubbed first, then ours are set: ours win.
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
        assert_eq!(env_of(&cmd, "JX_CHARACTER_ID"), Some(Some("char-9".into())));
        assert_eq!(
            env_of(&cmd, "JX_DISPLAY_NAME"),
            Some(Some("Lone Pine".into()))
        );
        // Unrelated variables are left alone.
        assert_eq!(env_of(&cmd, "PATH"), None);
    }

    #[test]
    fn this_systems_injection_vars_are_removed() {
        for name in platform::INJECTION_EXAMPLES {
            let cmd = base_command_with("/a", &id(), [OsString::from(name)]);
            assert_eq!(env_of(&cmd, name), Some(None), "{name}");
        }
    }

    #[test]
    fn launch_identity_debug_redacts() {
        assert!(!format!("{:?}", id()).contains("sess-123"));
    }

    #[test]
    fn a_game_runs_until_what_it_started_ends_too() {
        let started = Instant::now();
        // Ends at once and leaves another program behind.
        #[cfg(windows)]
        let cmd = {
            let mut cmd = Command::new("cmd");
            cmd.args(["/c", "start", "/b", "ping", "-n", "4", "127.0.0.1"]);
            cmd
        };
        #[cfg(unix)]
        let cmd = {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "sleep 3 &"]);
            cmd
        };
        spawn_detached(cmd).unwrap().wait(|| {});
        let took = started.elapsed();
        assert!(took > Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn a_game_that_fails_says_how() {
        let ends_with = |code: &str| {
            let ended = spawn_detached(shell(&format!("exit {code}"))).unwrap();
            ended.wait(|| {}).failure
        };
        assert_eq!(ends_with("0"), None);
        let failure = ends_with("3").unwrap();
        assert!(failure.status.ends_with(": 3") && !failure.is_crash);
        #[cfg(windows)]
        let (crash, closed) = ("exit -1073741819", "exit -1073741510");
        #[cfg(unix)]
        let (crash, closed) = ("kill -SEGV $$", "kill -TERM $$");
        let ends = |text: &str| spawn_detached(shell(text)).unwrap().wait(|| {}).failure;
        assert!(ends(crash).unwrap().is_crash);
        assert!(!ends(closed).unwrap().is_crash);
    }

    fn shell(text: &str) -> Command {
        #[cfg(windows)]
        let (shell, option) = ("cmd", "/c");
        #[cfg(unix)]
        let (shell, option) = ("sh", "-c");
        let mut cmd = Command::new(shell);
        cmd.args([option, text]);
        cmd
    }

    /// A game, and how long it took to stop.
    fn stopped(cmd: Command) -> (Ended, Duration) {
        let game = spawn_detached(cmd).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let asked = Instant::now();
        game.stop.stop();
        // A second click changes nothing.
        game.stop.stop();
        let ended = game.wait(|| {});
        (ended, asked.elapsed())
    }

    #[test]
    fn a_stopped_game_ends_with_what_it_started() {
        #[cfg(windows)]
        let text = "ping -n 30 127.0.0.1 > nul";
        #[cfg(unix)]
        let text = "sleep 30 & sleep 30";
        let (ended, took) = stopped(shell(text));
        assert!(ended.stopped);
        assert!(took < Duration::from_secs(8), "{took:?}");
    }

    /// Also when the program that was started didn't look like a launcher. Only
    /// where a shell counts as part of the game.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_game_that_outlives_what_was_started_is_ended() {
        let text = "(trap '' TERM; while :; do sleep 0.1; done) & wait";
        let cmd = shell(text);
        let running = spawn_detached_then(cmd, None, Duration::ZERO, || {}).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let asked = Instant::now();
        running.stop.stop();
        assert!(running.wait(|| {}).stopped);
        assert!(asked.elapsed() >= CLOSES_WITHIN, "it wasn't gone yet");
    }

    #[cfg(unix)]
    #[test]
    fn a_game_that_does_not_listen_is_ended() {
        let (ended, took) = stopped(shell("trap '' TERM; while :; do sleep 0.1; done"));
        assert!(ended.stopped);
        assert!(
            took >= CLOSES_WITHIN && took < Duration::from_secs(8),
            "{took:?}"
        );
    }

    #[test]
    fn what_a_game_prints_is_in_its_log() {
        use crate::clients::Client;
        use crate::clients::game_log::Logs;
        let dir = tempfile::tempdir().unwrap();
        let logs = Logs::new(dir.path().join("logs"), dir.path());
        let log = logs.begin(Client::Hdos, &id(), "Lone Pine").unwrap();
        let way = Way {
            wrapper: &Wrapper::default(),
            log: Some(&log),
        };
        let game = way.start(shell("echo hello&& echo oops 1>&2")).unwrap();
        game.wait(|| {});
        let text = logs.starts()[0].file.clone();
        let text = logs.read(&text).unwrap();
        let lines: Vec<_> = text.lines().map(str::trim).collect();
        assert_eq!(lines, ["hello", "oops"]);
    }

    /// A real program starts "the game", which gets everything meant for it.
    #[test]
    fn a_wrapper_starts_the_game_with_its_variables_and_folder() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let (text, exe, args) = (
            r#"EXTRA=more cmd /c %command%"#,
            "cmd",
            ["/c", "echo %JX_CHARACTER_ID% %EXTRA%> out.txt"],
        );
        #[cfg(unix)]
        let (text, exe, args) = (
            "EXTRA=more env %command%",
            "sh",
            ["-c", "echo $JX_CHARACTER_ID $EXTRA > out.txt"],
        );
        let mut game = base_command(exe, &id());
        game.args(args).current_dir(dir.path());
        let wrapper = Wrapper::parse(text).unwrap();
        let way = Way {
            wrapper: &wrapper,
            log: None,
        };
        way.start(game).unwrap().wait(|| {});
        let written = std::fs::read_to_string(dir.path().join("out.txt")).unwrap();
        assert_eq!(written.trim(), "char-9 more");
    }

    #[test]
    fn spawn_failure_is_reported_without_details() {
        let cmd = Command::new("/nonexistent/binary");
        assert!(matches!(spawn_detached(cmd), Err(LaunchError::Spawn(_))));
    }
}
