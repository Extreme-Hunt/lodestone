//! What every game launch shares: who logs in, a clean environment, and
//! starting the process on its own. What is started, and how it is checked
//! first, is per system in `platform`.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::process::{Command, Stdio};
use std::sync::Arc;
#[cfg(test)]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::clients::hdos::HdosError;
use crate::clients::runelite::RuneLiteError;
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
/// Nobody played it yet.
const AT_ONCE: Duration = Duration::from_secs(10);
/// Long enough for a launcher that first updates itself.
const LAUNCHER_AT_MOST: Duration = Duration::from_secs(5 * 60);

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

impl std::fmt::Debug for Front {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Front")
    }
}

/// The game it belongs to already has a number.
impl PartialEq for Front {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A started game.
pub struct Running {
    end: Receiver<String>,
    pub front: Option<Front>,
}

impl Running {
    /// Waits until the program that was started, and all that it started,
    /// ended. Says how when that was with an error, right after the start.
    pub fn wait(self) -> Option<String> {
        // Otherwise the other end is dropped with the process.
        self.end.recv().ok()
    }

    #[cfg(test)]
    pub fn fake() -> (Sender<String>, Self) {
        let (end, running) = channel();
        let running = Self {
            end: running,
            front: None,
        };
        (end, running)
    }
}

/// Start the child on its own, detached from our stdio, so it keeps running
/// when Lodestone closes.
pub fn spawn_detached(cmd: Command) -> Result<Running, LaunchError> {
    spawn_detached_then(cmd, LAUNCHER_AT_MOST, || {})
}

/// The same. A program that ends within `launcher_at_most` is a launcher, whose
/// game goes on. `then` is done when the program itself ends. It is dropped
/// when the start fails.
pub fn spawn_detached_then(
    mut cmd: Command,
    launcher_at_most: Duration,
    then: impl FnOnce() + Send + 'static,
) -> Result<Running, LaunchError> {
    platform::detach(&mut cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| LaunchError::Spawn(e.kind().to_string()))?;
    let (end, running) = channel();
    let family = Arc::new(platform::Family::of(&child));
    let front = platform::CAN_SHOW.then(|| {
        let family = family.clone();
        Front::new(move || platform::show(&family))
    });
    let started = Instant::now();
    std::thread::spawn(move || {
        // Reap it when it exits so it does not linger as a zombie.
        let status = child.wait();
        then();
        // RuneLite's launcher ends once it has started the game itself. What is
        // left after a longer time is something else, such as a browser that
        // was opened from the game.
        let was_launcher = started.elapsed() < launcher_at_most;
        while was_launcher && family.is_running() {
            std::thread::sleep(FAMILY_CHECK);
        }
        if let Ok(status) = status
            && !status.success()
            && started.elapsed() < AT_ONCE
        {
            let _ = end.send(status.to_string());
        }
    });
    Ok(Running {
        end: running,
        front,
    })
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
        spawn_detached(cmd).unwrap().wait();
        let took = started.elapsed();
        assert!(took > Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn a_game_that_stops_at_once_says_how() {
        let ends_with = |code: &str| {
            #[cfg(windows)]
            let (shell, option) = ("cmd", "/c");
            #[cfg(unix)]
            let (shell, option) = ("sh", "-c");
            let mut cmd = Command::new(shell);
            cmd.args([option, &format!("exit {code}")]);
            spawn_detached(cmd).unwrap().wait()
        };
        assert_eq!(ends_with("0"), None);
        assert!(ends_with("3").unwrap().ends_with(": 3"));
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
        let wrapper = crate::clients::wrapper::Wrapper::parse(text).unwrap();
        spawn_detached(wrapper.around(game)).unwrap().wait();
        let written = std::fs::read_to_string(dir.path().join("out.txt")).unwrap();
        assert_eq!(written.trim(), "char-9 more");
    }

    #[test]
    fn spawn_failure_is_reported_without_details() {
        let cmd = Command::new("/nonexistent/binary");
        assert!(matches!(spawn_detached(cmd), Err(LaunchError::Spawn(_))));
    }
}
