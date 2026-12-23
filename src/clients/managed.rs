//! The launcher for systems where Lodestone keeps its own RuneLite.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::download::{HttpWeb, Web};
use super::launch::{LaunchError, LaunchIdentity, Running, spawn_detached};
use super::runelite::{self, RuneLiteError, install};
use super::wrapper::Wrapper;
use super::{Launcher, RuneLite, Step};
use crate::platform;

/// Starts one of Jagex's own clients.
pub type Start = fn(&Path, &LaunchIdentity, &Wrapper) -> Result<Running, LaunchError>;

pub struct ManagedLauncher {
    dir: PathBuf,
    web: Box<dyn Web>,
    start_rs3: Start,
    start_old_school: Start,
}

impl ManagedLauncher {
    /// `dir` is where RuneLite and its Java go.
    pub fn new(dir: PathBuf, start_rs3: Start, start_old_school: Start) -> Self {
        Self {
            dir,
            web: Box::new(HttpWeb::new()),
            start_rs3,
            start_old_school,
        }
    }

    fn prepare(
        &self,
        own_jar: Option<&Path>,
        home: &Path,
        id: Option<&LaunchIdentity>,
        tell: &dyn Fn(Step),
    ) -> Result<Command, RuneLiteError> {
        if own_jar.is_some_and(|jar| !jar.is_file()) {
            return Err(RuneLiteError::OwnJarGone);
        }
        if !self.dir.to_str().is_some_and(platform::java_can_read) {
            return Err(RuneLiteError::UnreadableUserFolder);
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let mut installed = install::ensure(self.web.as_ref(), &self.dir, now, tell)?;
        if let Some(jar) = own_jar {
            installed.jar = jar.into();
        }
        let work = install::clean_work_dir(&self.dir)?;
        let cmd = runelite::command(&installed, &work, home, id)?;
        if !home.is_dir() {
            platform::create_private_dir(home)
                .map_err(|_| RuneLiteError::HomeUnusable(home.into()))?;
        }
        Ok(cmd)
    }
}

impl Launcher for ManagedLauncher {
    fn runelite(
        &self,
        which: RuneLite,
        id: &LaunchIdentity,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        let cmd = self.prepare(which.jar, which.home, Some(id), tell)?;
        spawn_detached(which.wrapper.around(cmd))
    }

    fn configure_runelite(
        &self,
        _app_override: Option<&Path>,
        home: &Path,
        tell: &dyn Fn(Step),
    ) -> Result<(), LaunchError> {
        let mut cmd = self.prepare(None, home, None, tell)?;
        cmd.arg("--configure");
        spawn_detached(cmd).map(drop)
    }

    fn rs3(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        wrapper: &Wrapper,
    ) -> Result<Running, LaunchError> {
        (self.start_rs3)(app, id, wrapper)
    }

    fn old_school(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        wrapper: &Wrapper,
    ) -> Result<Running, LaunchError> {
        (self.start_old_school)(app, id, wrapper)
    }

    fn find_runelite(&self, _app_override: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn runelite_version(&self) -> Option<String> {
        install::version(&self.dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::launch::tests::id;
    use crate::clients::runelite::install::tests::published;

    #[test]
    fn starts_the_checked_files_in_a_folder_without_launcher_settings() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ManagedLauncher {
            dir: dir.path().join("runelite"),
            web: Box::new(published()),
            start_rs3: |_, _, _| unreachable!(),
            start_old_school: |_, _, _| unreachable!(),
        };
        let home = dir.path().join("new home");
        let cmd = launcher.prepare(None, &home, Some(&id()), &|_| {}).unwrap();
        let work = cmd.get_current_dir().unwrap().to_owned();
        std::fs::write(work.join("settings.json"), "{}").unwrap();

        let cmd = launcher.prepare(None, &home, Some(&id()), &|_| {}).unwrap();
        assert_eq!(cmd.get_current_dir(), Some(work.as_path()));
        assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
        assert!(Path::new(cmd.get_program()).starts_with(&launcher.dir));
        assert!(home.is_dir());
        assert_eq!(launcher.runelite_version().as_deref(), Some("1.0"));

        // A folder inside a file can't be made.
        let blocked = dir.path().join("file");
        std::fs::write(&blocked, "x").unwrap();
        let result = launcher.prepare(None, &blocked.join("home"), Some(&id()), &|_| {});
        assert!(matches!(result, Err(RuneLiteError::HomeUnusable(_))));

        // The user's own jar runs with the same Java.
        let own = dir.path().join("own.jar");
        let with_own = || launcher.prepare(Some(&own), &home, Some(&id()), &|_| {});
        assert!(matches!(with_own(), Err(RuneLiteError::OwnJarGone)));
        std::fs::write(&own, "jar").unwrap();
        let own_cmd = with_own().unwrap();
        assert_eq!(own_cmd.get_program(), cmd.get_program());
        assert_eq!(own_cmd.get_args().last(), Some(own.as_os_str()));
    }
}
