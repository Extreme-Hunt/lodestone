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
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use url::Url;

use super::Step;
use super::download::{DownloadError, Web, sha256_hex};
use super::launch::{LaunchError, LaunchIdentity, Running, base_command, spawn_detached_then};
use super::runelite::archive::hash_file;
use super::runelite::options::NO_ATTACH;
use super::runelite::{RuneLiteError, home_option};
use super::wrapper::Wrapper;
use crate::files::remove;
use crate::platform;
use crate::secret::Secret;

/// It is the same one since 2022. A newer one needs a newer Lodestone.
const LAUNCHER_URL: &str = "https://cdn.hdos.dev/launcher/v8/hdos-launcher.jar";
const LAUNCHER_SHA256: &str = "d3475d791fa8bfa4e3ae7fa9b1c5e86a8e02d1e93f88ff4776582af78ea92fc0";
const LAUNCHER: &str = "hdos-launcher.jar";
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

    /// Whether the launcher was downloaded.
    pub fn is_installed(&self) -> bool {
        self.dir.join(LAUNCHER).is_file()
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
        wrapper: &Wrapper,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        let lock = home.join(LOCK);
        self.wait_for_others(&lock)?;
        // One of an earlier Lodestone, perhaps after a crash. Nobody reads
        // them any more: no other launcher is running.
        let logins = self.dir.join(LOGINS);
        self.clear(&logins);
        let login = PrivateFile::new(&logins, &id.session_id)?;
        let cmd = command(java, jar, &login.0, home, id)?;
        if !home.join("hdos/code").is_dir() {
            tell(Step::Note(
                "HDOS first downloads the game itself, in its own window".into(),
            ));
        }
        let running = spawn_detached_then(wrapper.around(cmd), move || {
            std::thread::spawn(move || {
                std::thread::sleep(READ_WITHIN);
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

    fn clear(&self, logins: &Path) {
        // A game of this Lodestone has just read its own, or is about to.
        let is_recent = |path: &Path| {
            let changed = fs::metadata(path).and_then(|m| m.modified());
            changed.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < 4 * READ_WITHIN))
        };
        for file in fs::read_dir(logins).into_iter().flatten().flatten() {
            if !is_recent(&file.path()) {
                let _ = remove(&file.path());
            }
        }
    }
}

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
        let path = dir.join(format!("{}-{number}", std::process::id()));
        remove(&path)?;
        let mut file = platform::create_file(&path, false)?;
        let this = Self(path);
        // The game must not tell it to a program that asks its Java either.
        writeln!(file, "-DJX_SESSION_ID={session}")?;
        writeln!(file, "{NO_ATTACH}")?;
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
        assert!(!s.hdos.is_installed());
        web.set(LAUNCHER_URL, "jar");
        let jar = s.hdos.launcher(&web, &|_| {}).unwrap();
        assert!(s.hdos.is_installed());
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
        assert_eq!(
            text,
            "-DJX_SESSION_ID=sess-123\n-XX:+DisableAttachMechanism\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let folder = fs::metadata(s.hdos.dir.join(LOGINS)).unwrap();
            assert_eq!(folder.permissions().mode() & 0o777, 0o700);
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
        let start = |home: &Path| {
            let wrapper = Wrapper::default();
            s.hdos
                .start(&missing, Path::new("a.jar"), home, &id(), &wrapper, &|_| {})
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

    #[test]
    fn logins_that_were_left_behind_go_at_the_next_start() {
        let s = Setup::new();
        let logins = s.hdos.dir.join(LOGINS);
        fs::create_dir_all(&logins).unwrap();
        let (old, new) = (logins.join("1-0"), logins.join("2-0"));
        fs::write(&new, "").unwrap();
        let file = fs::File::create(&old).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        s.hdos.clear(&logins);
        assert_eq!(s.logins(), [new]);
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
                }
            }"#;
        let java = std::env::var_os("LODESTONE_TEST_JAVA").expect("set LODESTONE_TEST_JAVA");
        let s = Setup::new();
        let file = PrivateFile::new(&s.hdos.dir.join(LOGINS), &id().session_id).unwrap();
        let source = s.home.join("Fake.java");
        fs::write(&source, SOURCE).unwrap();
        let from = command(Path::new(&java), &source, &file.0, &s.home, &id()).unwrap();
        let mut cmd = Command::new(from.get_program());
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
        std::thread::sleep(Duration::from_secs(5));
        assert!(!platform::is_locked(&s.home.join(LOCK)));
    }
}
