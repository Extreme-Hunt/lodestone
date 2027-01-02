//! HDOS, a client for Old School by others. Its launcher fetches the game
//! itself, into `hdos` in the user's home folder.
//!
//! That launcher takes the login from the environment and puts it on the
//! command line of the game, which on many systems everyone can read. So it
//! doesn't get the session: it then writes `MISSING-JX_SESSION_ID` there, and
//! Java replaces that by what is in a private file. Only the name of the file
//! can be seen.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use url::Url;

use super::Step;
use super::download::{DownloadError, Web, sha256_hex};
use super::launch::{LaunchError, LaunchIdentity, Running, Way, base_command};
use super::runelite::archive::hash_file;
use super::runelite::options::NO_ATTACH;
use super::runelite::{RuneLiteError, home_option};
use crate::files::remove;
use crate::platform;
use crate::secret::Secret;

/// It is the same one since 2022. A newer one needs a newer Lodestone.
const LAUNCHER_URL: &str = "https://cdn.hdos.dev/launcher/v8/hdos-launcher.jar";
const LAUNCHER_SHA256: &str = "d3475d791fa8bfa4e3ae7fa9b1c5e86a8e02d1e93f88ff4776582af78ea92fc0";
pub const LAUNCHER: &str = "hdos-launcher.jar";
const MAX_LAUNCHER: u64 = 10 * 1024 * 1024;
/// Where the private files go.
const LOGINS: &str = "hdos-logins";
/// HDOS holds this while it looks for updates, and a second launcher then
/// stops with an error.
const LOCK: &str = "hdos/gettingdown.lock";
/// A launcher that was just started may not hold it yet.
const LOCKS_WITHIN: Duration = Duration::from_secs(5);
const WAIT_AT_MOST: Duration = Duration::from_secs(15);
const LOOK: Duration = Duration::from_millis(250);
/// The launcher ends when the game has started; this is for a slow computer.
const READ_WITHIN: Duration = Duration::from_secs(5);
/// The login goes after this many times of [`READ_WITHIN`], whatever runs.
const READS_AT_MOST: usize = 120;

#[derive(Debug, thiserror::Error)]
pub enum HdosError {
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error(
        "its launcher isn’t the one that Lodestone knows — update Lodestone, or try again later"
    )]
    Changed,
    #[error(transparent)]
    Java(#[from] RuneLiteError),
    #[error("the login has an unexpected form")]
    Login,
    #[error("your home folder {0}")]
    Home(&'static str),
    #[error(
        "HDOS is still getting its files for another character — try again when that game is open"
    )]
    Busy,
    #[error("disk problem: {0}")]
    Io(#[from] std::io::Error),
}

pub struct Hdos {
    /// For the launcher and the private files.
    dir: PathBuf,
    sha256: &'static str,
    started: Mutex<Option<Instant>>,
}

impl Hdos {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            sha256: LAUNCHER_SHA256,
            started: Mutex::new(None),
        }
    }

    /// The checked launcher, downloaded where needed.
    pub fn launcher(&self, web: &dyn Web, tell: &dyn Fn(Step)) -> Result<PathBuf, HdosError> {
        let jar = self.dir.join(LAUNCHER);
        if hash_file(&jar).is_ok_and(|h| h == self.sha256) {
            return Ok(jar);
        }
        let url = Url::parse(LAUNCHER_URL);
        let url = url.map_err(|_| DownloadError::BadUrl(LAUNCHER_URL.into()))?;
        tell(Step::Downloading { bytes: 500_000 });
        let body = web.get(&url, MAX_LAUNCHER, &|_| {})?.body;
        if sha256_hex(&body) != self.sha256 {
            return Err(HdosError::Changed);
        }
        platform::create_private_dir(&self.dir)?;
        crate::files::replace(&jar, &body)?;
        Ok(jar)
    }

    /// Starts the checked `jar` with the checked `java`. `home` is the user's
    /// own home folder: all accounts and characters share HDOS's settings.
    pub fn start(
        &self,
        java: &Path,
        jar: &Path,
        home: &Path,
        id: &LaunchIdentity,
        way: Way,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        let lock = home.join(LOCK);
        self.wait_for_others(&lock)?;
        // Getting Java and waiting took time.
        if !hash_file(jar).is_ok_and(|h| h == self.sha256) {
            return Err(HdosError::Changed.into());
        }
        let logins = self.dir.join(LOGINS);
        let login = PrivateFile::new(&logins, &id.session_id)?;
        let cmd = command(java, jar, &login.0, home, id)?;
        if !home.is_dir() {
            platform::create_private_dir(home).map_err(HdosError::from)?;
        }
        if !home.join("hdos/code").is_dir() {
            tell(Step::Note(
                "HDOS first downloads the game itself, in its own window".into(),
            ));
        }
        let running = way.start_then(cmd, move || {
            std::thread::spawn(move || {
                until_read(|| platform::is_locked(&lock), READ_WITHIN);
                drop(login);
            });
        })?;
        *self.started.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        Ok(running)
    }

    fn wait_for_others(&self, lock: &Path) -> Result<(), HdosError> {
        let started = *self.started.lock().unwrap_or_else(|e| e.into_inner());
        let waits = Instant::now();
        loop {
            let is_starting = started.is_some_and(|at| at.elapsed() < LOCKS_WITHIN);
            if !is_starting && !platform::is_locked(lock) {
                return Ok(());
            }
            if waits.elapsed() >= WAIT_AT_MOST {
                return Err(HdosError::Busy);
            }
            std::thread::sleep(LOOK);
        }
    }

    /// Removes what a Lodestone left that ended while HDOS started.
    pub fn clear_leftovers(&self, home: &Path) {
        let (logins, lock) = (self.dir.join(LOGINS), home.join(LOCK));
        std::thread::spawn(move || {
            clear_leftovers(
                &logins,
                || platform::is_locked(&lock),
                Duration::from_secs(1),
            );
        });
    }
}

/// A launch command of the user's own may end at once, while HDOS's launcher
/// is still to start, or busy with a download.
fn until_read(is_locked: impl Fn() -> bool, look: Duration) {
    for _ in 0..READS_AT_MOST {
        std::thread::sleep(look);
        if !is_locked() {
            return;
        }
    }
}

/// How often in a row HDOS's launcher must be gone.
const FREE_LOOKS: usize = 10;

/// HDOS may still be busy with its first download, and only reads its file
/// after that.
fn clear_leftovers(logins: &Path, is_locked: impl Fn() -> bool, look: Duration) {
    let files = fs::read_dir(logins).into_iter().flatten().flatten();
    let is_ours = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // These go by themselves.
        name.starts_with(this_run())
    };
    let left: Vec<_> = files.map(|f| f.path()).filter(|p| !is_ours(p)).collect();
    if left.is_empty() {
        return;
    }
    let mut free = 0;
    while free < FREE_LOOKS {
        free = if is_locked() { 0 } else { free + 1 };
        std::thread::sleep(look);
    }
    for path in left {
        let _ = remove(&path);
    }
}

/// Starts the names of this run's private files. The number of a program is
/// used again, so the time is in it.
fn this_run() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |d| d.as_millis());
        format!("{}-{now}-", std::process::id())
    })
}

/// Next to the session, for Java: no other program may ask it for the session,
/// and it may not write it in a crash report or in the file with its numbers.
const GUARDS: [&str; 3] = [
    NO_ATTACH,
    "-XX:+SuppressFatalErrorMessage",
    "-XX:-UsePerfData",
];

/// Holds the session as an option for Java, in a folder that only the user can
/// open. Gone when this is dropped.
struct PrivateFile(PathBuf);

impl PrivateFile {
    fn new(dir: &Path, session: &Secret) -> Result<Self, HdosError> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"._~+/=-".contains(&b);
        let session = session.expose();
        // Anything else could add options of its own.
        if session.is_empty() || !session.bytes().all(is_plain) {
            return Err(HdosError::Login);
        }
        platform::create_private_dir(dir)?;
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{}{number}", this_run()));
        remove(&path)?;
        let mut file = platform::create_private_file(&path)?;
        let this = Self(path);
        writeln!(file, "-DJX_SESSION_ID={session}")?;
        for guard in GUARDS {
            writeln!(file, "{guard}")?;
        }
        Ok(this)
    }
}

impl Drop for PrivateFile {
    fn drop(&mut self) {
        let _ = remove(&self.0);
    }
}

fn command(
    java: &Path,
    jar: &Path,
    login: &Path,
    home: &Path,
    id: &LaunchIdentity,
) -> Result<Command, HdosError> {
    let home_option = home_option(home).map_err(|e| match e {
        RuneLiteError::Home(why) => HdosError::Home(why),
        e => e.into(),
    })?;
    let login = login
        .to_str()
        .filter(|p| !p.contains(['"', '\n', '\r']) && platform::java_can_read(p))
        .ok_or(RuneLiteError::UnreadableUserFolder)?;
    let mut cmd = base_command(java, id);
    cmd.env_remove("JX_SESSION_ID");
    // The one variable that wins from the command line. The launcher and the
    // game both read it.
    let options = format!("-XX:VMOptionsFile=\"{login}\" {home_option}");
    cmd.env("_JAVA_OPTIONS", options);
    // Else the launcher writes what the game says to `hdos/launcher.log`.
    cmd.arg("-Dno_log_redir=true").arg("-jar").arg(jar);
    cmd.current_dir(home);
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::download::tests::FakeWeb;
    use crate::clients::launch::tests::{env_of, id};

    struct Setup {
        dir: tempfile::TempDir,
        hdos: Hdos,
        home: PathBuf,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("a home");
            fs::create_dir_all(home.join("hdos")).unwrap();
            let sha256: &str = sha256_hex(b"jar").leak();
            let hdos = Hdos {
                sha256,
                ..Hdos::new(dir.path().join("a folder"))
            };
            Self { dir, hdos, home }
        }

        fn logins(&self) -> Vec<PathBuf> {
            let files = fs::read_dir(self.hdos.dir.join(LOGINS));
            let files = files.into_iter().flatten().flatten();
            files.map(|f| f.path()).collect()
        }
    }

    #[test]
    fn the_launcher_must_be_the_known_one() {
        let s = Setup::new();
        let web = FakeWeb::default();
        web.set(LAUNCHER_URL, "another");
        let refused = s.hdos.launcher(&web, &|_| {});
        assert!(matches!(refused, Err(HdosError::Changed)));
        assert!(!s.hdos.dir.exists());
        web.set(LAUNCHER_URL, "jar");
        let jar = s.hdos.launcher(&web, &|_| {}).unwrap();
        web.take_calls();
        s.hdos.launcher(&web, &|_| {}).unwrap();
        assert!(web.take_calls().is_empty(), "checked, not downloaded");
        fs::write(&jar, "changed").unwrap();
        s.hdos.launcher(&web, &|_| {}).unwrap();
        assert_eq!(fs::read(&jar).unwrap(), b"jar");
    }

    #[test]
    fn the_session_is_only_in_the_private_file() {
        let s = Setup::new();
        let file = PrivateFile::new(&s.hdos.dir.join(LOGINS), &id().session_id).unwrap();
        let cmd = command(
            Path::new("java"),
            Path::new("a.jar"),
            &file.0,
            &s.home,
            &id(),
        )
        .unwrap();
        assert!(!format!("{cmd:?}").contains("sess-123"));
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(None));
        assert_eq!(env_of(&cmd, "JX_CHARACTER_ID"), Some(Some("char-9".into())));
        assert_eq!(cmd.get_current_dir(), Some(s.home.as_path()));
        let options = env_of(&cmd, "_JAVA_OPTIONS").flatten().unwrap();
        let expected = format!(
            "-XX:VMOptionsFile=\"{}\" -Duser.home=\"{}\"",
            file.0.display(),
            s.home.display()
        );
        assert_eq!(options, expected.as_str());
        let text = fs::read_to_string(&file.0).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("-DJX_SESSION_ID=sess-123"));
        // Written out: without one of these, other programs can get the login.
        let guards = [
            "-XX:+DisableAttachMechanism",
            "-XX:+SuppressFatalErrorMessage",
            "-XX:-UsePerfData",
        ];
        assert!(lines.eq(guards));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let folder = fs::metadata(s.hdos.dir.join(LOGINS)).unwrap();
            assert_eq!(folder.permissions().mode() & 0o777, 0o700);
            let file = fs::metadata(&file.0).unwrap();
            assert_eq!(file.permissions().mode() & 0o777, 0o600);
        }
        drop(file);
        assert!(s.logins().is_empty());
    }

    #[test]
    fn a_session_that_could_add_options_is_refused() {
        let s = Setup::new();
        for bad in ["", "a b", "a\nb", "a\"b", "a'b", "a#b", "é"] {
            let refused = PrivateFile::new(&s.hdos.dir.join(LOGINS), &Secret::new(bad));
            assert!(matches!(refused, Err(HdosError::Login)), "{bad:?}");
        }
        assert!(s.logins().is_empty());
    }

    #[test]
    fn a_start_that_fails_leaves_no_login() {
        let s = Setup::new();
        let missing = s.dir.path().join("no java");
        let jar = s.dir.path().join("a.jar");
        fs::write(&jar, "jar").unwrap();
        let start = |home: &Path| {
            s.hdos
                .start(&missing, &jar, home, &id(), Way::PLAIN, &|_| {})
        };
        assert!(matches!(start(&s.home), Err(LaunchError::Spawn(_))));
        assert!(s.logins().is_empty());
        let odd = s.dir.path().join("a\"b");
        assert!(matches!(
            start(&odd),
            Err(LaunchError::Hdos(HdosError::Home(_)))
        ));
        assert!(s.logins().is_empty());
    }

    /// In a Flatpak it is a folder of Lodestone's own, which isn't there at first.
    #[test]
    #[cfg(unix)]
    fn a_home_that_is_not_there_yet_is_made() {
        let s = Setup::new();
        let jar = s.dir.path().join("a.jar");
        fs::write(&jar, "jar").unwrap();
        let home = s.dir.path().join("new/home");
        let java = Path::new("/usr/bin/true");
        let started = s.hdos.start(java, &jar, &home, &id(), Way::PLAIN, &|_| {});
        assert!(started.is_ok(), "{:?}", started.err());
        assert!(home.is_dir());
    }

    #[test]
    fn the_login_stays_while_the_launcher_of_hdos_runs() {
        let looks = |busy: usize| {
            let seen = std::cell::Cell::new(0);
            let is_locked = || {
                seen.set(seen.get() + 1);
                seen.get() <= busy
            };
            until_read(is_locked, Duration::ZERO);
            seen.get()
        };
        assert_eq!(looks(0), 1);
        assert_eq!(looks(3), 4);
        // Something else may hold it for good.
        assert_eq!(looks(usize::MAX), READS_AT_MOST);
    }

    #[test]
    fn logins_that_an_earlier_lodestone_left_go_but_never_our_own() {
        let s = Setup::new();
        let logins = s.hdos.dir.join(LOGINS);
        let ours = PrivateFile::new(&logins, &id().session_id).unwrap();
        fs::write(logins.join("1-0"), "").unwrap();
        // It asks some times whether HDOS's launcher runs, and that one does
        // at first.
        let answers = std::cell::RefCell::new(vec![false, false, true, false, true]);
        let seen = std::cell::Cell::new(0);
        clear_leftovers(
            &logins,
            || {
                seen.set(seen.get() + 1);
                assert_eq!(s.logins().len(), 2, "not while it may be read");
                answers.borrow_mut().pop().unwrap_or(false)
            },
            Duration::ZERO,
        );
        assert_eq!(s.logins(), std::slice::from_ref(&ours.0));
        assert!(seen.get() == 3 + FREE_LOOKS);
        // Nothing to wait for.
        clear_leftovers(&logins, || panic!("asked"), Duration::ZERO);
    }

    #[test]
    fn a_launcher_that_changed_while_waiting_is_not_started() {
        let s = Setup::new();
        let jar = s.dir.path().join("a.jar");
        fs::write(&jar, "changed").unwrap();
        let refused = s
            .hdos
            .start(Path::new("java"), &jar, &s.home, &id(), Way::PLAIN, &|_| {});
        assert!(matches!(
            refused,
            Err(LaunchError::Hdos(HdosError::Changed))
        ));
        assert!(s.logins().is_empty());
    }

    /// Needs a Java with `java File.java`, so a JDK.
    #[test]
    #[ignore = "needs LODESTONE_TEST_JAVA, the path of a JDK's java"]
    fn a_real_java_gets_the_session_and_nobody_else_sees_it() {
        const SOURCE: &str = r#"
            import java.nio.file.*;
            public class Fake {
                public static void main(String[] a) throws Exception {
                    String home = System.getProperty("user.home");
                    if (a.length == 0) {
                        // As HDOS's launcher does.
                        new ProcessBuilder(ProcessHandle.current().info().command().get(),
                            "-DJX_SESSION_ID=MISSING-JX_SESSION_ID",
                            System.getProperty("jdk.launcher.sourcefile", home + "/Fake.java"), "game").start();
                        return;
                    }
                    var lock = new java.io.RandomAccessFile(home + "/hdos/gettingdown.lock", "rw");
                    lock.getChannel().lock();
                    Files.writeString(Path.of(home, "said.new"), System.getProperty("JX_SESSION_ID")
                        + "\n" + System.getenv() + "\n" + ProcessHandle.current().pid());
                    Files.move(Path.of(home, "said.new"), Path.of(home, "said"));
                    Thread.sleep(4000);
                    if (System.getProperty("os.name").startsWith("Windows")) return;
                    // As a graphics driver may do.
                    new ProcessBuilder("kill", "-SEGV", "" + ProcessHandle.current().pid()).start();
                    Thread.sleep(3000);
                }
            }"#;
        let java = std::env::var_os("LODESTONE_TEST_JAVA").expect("set LODESTONE_TEST_JAVA");
        let s = Setup::new();
        let file = PrivateFile::new(&s.hdos.dir.join(LOGINS), &id().session_id).unwrap();
        let source = s.home.join("Fake.java");
        fs::write(&source, SOURCE).unwrap();
        let from = command(Path::new(&java), &source, &file.0, &s.home, &id()).unwrap();
        let mut cmd = Command::new(from.get_program());
        cmd.current_dir(from.get_current_dir().unwrap());
        for (name, value) in from.get_envs() {
            match value {
                Some(value) => cmd.env(name, value),
                None => cmd.env_remove(name),
            };
        }
        assert!(cmd.arg(&source).status().unwrap().success());
        let said = s.home.join("said");
        let end = Instant::now() + Duration::from_secs(20);
        while !said.exists() {
            assert!(Instant::now() < end, "it never started");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(platform::is_locked(&s.home.join(LOCK)));
        let said = fs::read_to_string(said).unwrap();
        let mut lines = said.lines();
        assert_eq!(lines.next(), Some("sess-123"));
        assert!(!lines.next().unwrap().contains("sess-123"), "environment");
        #[cfg(unix)]
        {
            let list = Command::new("ps").args(["-axwwo", "command"]).output();
            let list = String::from_utf8_lossy(&list.unwrap().stdout).into_owned();
            assert!(list.contains("MISSING-JX_SESSION_ID"));
            assert!(!list.contains("sess-123"), "command line");
        }
        // Once it has ended.
        std::thread::sleep(Duration::from_secs(6));
        assert!(!platform::is_locked(&s.home.join(LOCK)));
        // A crash report would hold the session.
        let files = fs::read_dir(&s.home).unwrap().flatten();
        let mut names = files.map(|f| f.file_name().into_string().unwrap());
        assert!(names.all(|name| !name.starts_with("hs_err")));
    }

    #[test]
    #[ignore = "downloads the launcher from HDOS"]
    fn live_install_of_hdos_is_the_known_one() {
        let dir = tempfile::tempdir().unwrap();
        let web = crate::clients::download::HttpWeb::new();
        Hdos::new(dir.path().into())
            .launcher(&web, &|_| {})
            .unwrap();
    }
}
