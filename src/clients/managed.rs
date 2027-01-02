//! The launcher for systems where Lodestone keeps its own RuneLite.

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::download::Web;
use super::hdos::{Hdos, HdosError};
use super::launch::{LaunchError, LaunchIdentity, Running, Way, spawn_detached};
use super::runelite::install::Installed;
use super::runelite::turns::Turns;
use super::runelite::{self, RuneLiteError, install, options, release};
use super::wrapper::Wrapper;
use super::{Launcher, RuneLite, Step};
use crate::platform;

/// Starts one of Jagex's own clients.
pub type Start = fn(&Path, &LaunchIdentity, Way) -> Result<Running, LaunchError>;

pub struct ManagedLauncher {
    dir: PathBuf,
    hdos: Hdos,
    turns: Turns,
    web: Box<dyn Web>,
    start_rs3: Start,
    start_old_school: Start,
}

impl ManagedLauncher {
    /// `dir` is where RuneLite, HDOS and their Java go.
    pub fn new(
        dir: PathBuf,
        web: impl Web + 'static,
        start_rs3: Start,
        start_old_school: Start,
    ) -> Self {
        Self {
            hdos: Hdos::new(dir.clone()),
            turns: Turns::default(),
            dir,
            web: Box::new(web),
            start_rs3,
            start_old_school,
        }
    }

    fn prepare(
        &self,
        own_jar: Option<&Path>,
        home: &Path,
        id: Option<&LaunchIdentity>,
        command: &Wrapper,
        tell: &dyn Fn(Step),
    ) -> Result<Command, RuneLiteError> {
        if own_jar.is_some_and(|jar| !jar.is_file()) {
            return Err(RuneLiteError::OwnJarGone);
        }
        let readable = |path: &Path| path.to_str().is_some_and(platform::java_can_read);
        if own_jar.is_some_and(|jar| !readable(jar)) {
            return Err(RuneLiteError::UnreadableOwnJar);
        }
        if !readable(&self.dir) {
            return Err(RuneLiteError::UnreadableUserFolder);
        }
        let (web, dir) = (self.web.as_ref(), &self.dir);
        let installed = match own_jar {
            None => install::ensure(web, dir, now(), tell)?,
            Some(jar) => Installed {
                jar: jar.into(),
                java: install::ensure_java(web, dir, &release::java_url(), now(), tell)?,
            },
        };
        let work = options::folder(home);
        let mut cmd = runelite::command(&installed, &work, home, id)?;
        for dir in [home, &work] {
            if !dir.is_dir() {
                platform::create_private_dir(dir)
                    .map_err(|_| RuneLiteError::HomeUnusable(home.into()))?;
            }
        }
        // Without a login the window to change them must still open.
        if id.is_some() {
            let chosen = options::check(home)?;
            if chosen.is_ipv4 {
                let home = runelite::home_option(home)?;
                cmd.env("JAVA_TOOL_OPTIONS", format!("{home} {}", options::IPV4));
            }
            // What RuneLite itself chooses without its own program.
            let knows = own_jar.is_none_or(is_launcher);
            if chosen.forks && knows && !command.gives("launch-mode") {
                cmd.arg("--launch-mode=JVM");
            }
        }
        Ok(cmd)
    }
}

/// Whether this jar is RuneLite's launcher. One that the user built can also be
/// the client, which stops at an option of the launcher.
fn is_launcher(jar: &Path) -> bool {
    let manifest = || {
        let mut jar = zip::ZipArchive::new(File::open(jar).ok()?).ok()?;
        let file = jar.by_name("META-INF/MANIFEST.MF").ok()?;
        let mut text = String::new();
        file.take(64 * 1024).read_to_string(&mut text).ok()?;
        Some(text)
    };
    let main = "Main-Class: net.runelite.launcher.Launcher";
    manifest().is_some_and(|text| text.lines().any(|line| line.trim_end() == main))
}

/// In seconds.
pub fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs() as i64)
}

impl Launcher for ManagedLauncher {
    fn runelite(
        &self,
        which: RuneLite,
        id: &LaunchIdentity,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        // The client itself gets no files.
        let has_launcher = which.jar.is_none_or(is_launcher);
        if has_launcher {
            self.turns.wait(which.home, tell);
        }
        let cmd = self.prepare(which.jar, which.home, Some(id), which.way.wrapper, tell)?;
        let turn = has_launcher.then(|| self.turns.begin(which.home));
        which.way.start_then(cmd, move || drop(turn))
    }

    fn configure_runelite(
        &self,
        _app_override: Option<&Path>,
        home: &Path,
        tell: &dyn Fn(Step),
    ) -> Result<(), LaunchError> {
        let mut cmd = self.prepare(None, home, None, &Wrapper::NONE, tell)?;
        cmd.arg("--configure");
        spawn_detached(cmd).map(drop)
    }

    fn hdos(
        &self,
        home: &Path,
        id: &LaunchIdentity,
        way: Way,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        let web = self.web.as_ref();
        let jar = self.hdos.launcher(web, tell)?;
        let java = install::ensure_java(web, &self.dir, &release::java_url(), now(), tell)
            .map_err(HdosError::from)?;
        self.hdos.start(&java, &jar, home, id, way, tell)
    }

    fn clear_leftovers(&self, home: &Path) {
        self.hdos.clear_leftovers(home);
    }

    fn rs3(&self, app: &Path, id: &LaunchIdentity, way: Way) -> Result<Running, LaunchError> {
        (self.start_rs3)(app, id, way)
    }

    fn old_school(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        way: Way,
    ) -> Result<Running, LaunchError> {
        (self.start_old_school)(app, id, way)
    }

    fn find_runelite(&self, _app_override: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn update_runelite(&self, at_once: bool, tell: &dyn Fn(Step)) -> Result<(), LaunchError> {
        if !self.dir.to_str().is_some_and(platform::java_can_read) {
            return Err(RuneLiteError::UnreadableUserFolder.into());
        }
        let web = self.web.as_ref();
        Ok(install::update_ahead(web, &self.dir, at_once, now(), tell)?)
    }

    fn runelite_version(&self) -> Option<String> {
        install::version(&self.dir)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;
    use crate::clients::launch::tests::{env_of, id};
    use crate::clients::runelite::install::tests::{only_java, published};

    #[test]
    fn starts_the_checked_files_with_the_options_of_that_home() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ManagedLauncher {
            hdos: Hdos::new(dir.path().join("runelite")),
            turns: Turns::default(),
            dir: dir.path().join("runelite"),
            web: Box::new(published()),
            start_rs3: |_, _, _| unreachable!(),
            start_old_school: |_, _, _| unreachable!(),
        };
        let home = dir.path().join("new home");
        let cmd = launcher
            .prepare(None, &home, Some(&id()), &Wrapper::NONE, &|_| {})
            .unwrap();
        let work = home.join(".runelite").join("launcher");
        assert_eq!(cmd.get_current_dir(), Some(work.as_path()));
        assert!(work.is_dir());

        // What Configure RuneLite saves there is kept, but checked.
        let options = work.join("settings.json");
        std::fs::write(&options, r#"{"scale":2.0}"#).unwrap();
        let cmd = launcher
            .prepare(None, &home, Some(&id()), &Wrapper::NONE, &|_| {})
            .unwrap();
        let kept = std::fs::read_to_string(&options).unwrap();
        assert_eq!(kept, r#"{"scale":2.0}"#);
        let java = |cmd: &Command| env_of(cmd, "JAVA_TOOL_OPTIONS").flatten().unwrap();
        let before = java(&cmd).into_string().unwrap();
        std::fs::write(&options, r#"{"ipv4":true}"#).unwrap();
        let cmd = launcher
            .prepare(None, &home, Some(&id()), &Wrapper::NONE, &|_| {})
            .unwrap();
        let ipv4 = format!("{before} -Djava.net.preferIPv4Stack=true");
        assert_eq!(java(&cmd), ipv4.as_str());
        std::fs::write(&options, r#"{"launchMode":"FORK"}"#).unwrap();
        let last = |text| {
            let command = Wrapper::parse(text).unwrap();
            let cmd = launcher.prepare(None, &home, Some(&id()), &command, &|_| {});
            cmd.unwrap().get_args().last().unwrap().to_owned()
        };
        assert_eq!(last("%command%"), "--launch-mode=JVM");
        let own_mode = last("%command% --launch-mode REFLECT");
        assert!(
            own_mode.to_string_lossy().ends_with(".jar"),
            "RuneLite refuses it twice"
        );
        std::fs::write(&options, r#"{"jvmArguments":"-javaagent:x"}"#).unwrap();
        let result = launcher.prepare(None, &home, Some(&id()), &Wrapper::NONE, &|_| {});
        assert!(matches!(result, Err(RuneLiteError::Options(_))));
        launcher
            .prepare(None, &home, None, &Wrapper::NONE, &|_| {})
            .unwrap();
        std::fs::remove_file(&options).unwrap();
        assert!(Path::new(cmd.get_program()).starts_with(&launcher.dir));
        assert!(home.is_dir());
        assert_eq!(launcher.runelite_version().as_deref(), Some("1.0"));

        // A folder inside a file can't be made.
        let blocked = dir.path().join("file");
        std::fs::write(&blocked, "x").unwrap();
        let result = launcher.prepare(
            None,
            &blocked.join("home"),
            Some(&id()),
            &Wrapper::NONE,
            &|_| {},
        );
        assert!(matches!(result, Err(RuneLiteError::HomeUnusable(_))));

        // The user's own jar runs with the same Java.
        let own = dir.path().join("own.jar");
        let with_own = || launcher.prepare(Some(&own), &home, Some(&id()), &Wrapper::NONE, &|_| {});
        assert!(matches!(with_own(), Err(RuneLiteError::OwnJarGone)));
        std::fs::write(&options, r#"{"launchMode":"FORK"}"#).unwrap();
        for (main, is_told) in [("launcher.Launcher", true), ("client.RuneLite", false)] {
            let mut jar = zip::ZipWriter::new(std::fs::File::create(&own).unwrap());
            let plain = zip::write::SimpleFileOptions::default();
            jar.start_file("META-INF/MANIFEST.MF", plain).unwrap();
            write!(
                jar,
                "Manifest-Version: 1.0\r\nMain-Class: net.runelite.{main}\r\n"
            )
            .unwrap();
            jar.finish().unwrap();
            let cmd = with_own().unwrap();
            let told = cmd.get_args().any(|arg| arg == "--launch-mode=JVM");
            assert_eq!(told, is_told, "only the launcher knows the option");
        }
        std::fs::remove_file(&options).unwrap();
        std::fs::write(&own, "jar").unwrap();
        let own_cmd = with_own().unwrap();
        assert_eq!(own_cmd.get_program(), cmd.get_program());
        assert_eq!(own_cmd.get_args().last(), Some(own.as_os_str()));
        // Which needs nothing of RuneLite's makers.
        let without = ManagedLauncher {
            hdos: Hdos::new(dir.path().join("java")),
            turns: Turns::default(),
            dir: dir.path().join("java"),
            web: Box::new(only_java()),
            start_rs3: |_, _, _| unreachable!(),
            start_old_school: |_, _, _| unreachable!(),
        };
        let own_cmd = without.prepare(Some(&own), &home, Some(&id()), &Wrapper::NONE, &|_| {});
        assert_eq!(own_cmd.unwrap().get_args().last(), Some(own.as_os_str()));
        let strange = dir.path().join("Жук 日本.jar");
        std::fs::write(&strange, "jar").unwrap();
        let result = launcher.prepare(Some(&strange), &home, Some(&id()), &Wrapper::NONE, &|_| {});
        let readable = platform::java_can_read(strange.to_str().unwrap());
        assert_eq!(result.is_ok(), readable);
    }
}
