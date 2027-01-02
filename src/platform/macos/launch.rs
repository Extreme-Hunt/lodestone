//! Launching the game clients: every check runs before the game is started.
//! RuneLite and the official Old School client run from a copy for each
//! character, so that each keeps its own icon in the Dock.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use super::consts::{OLD_SCHOOL_EXE, RS3_EXE, RUNELITE_BUNDLE_ID, RUNELITE_EXE};
use super::copies::{self, App};
use super::runelite::{self, Getting};
use super::verify::{
    SETTINGS_REL, check_runelite_vmargs, verify_old_school, verify_own_runelite, verify_rs3,
    verify_runelite, verify_runelite_original,
};
use super::{hdos_app, rs3_game};
use crate::clients::download::Web;
use crate::clients::hdos::{Hdos, HdosError};
use crate::clients::launch::{
    LaunchError, LaunchIdentity, Running, Way, base_command, clean_command,
};
use crate::clients::managed::now;
use crate::clients::rs3::World;
use crate::clients::runelite::archive::{Files, hash_folder};
use crate::clients::runelite::turns::{Turn, Turns};
use crate::clients::runelite::{RuneLiteError, install, options, release};
use crate::clients::{Launcher, RuneLite, Step};
use crate::log;
use crate::verify::VerifyError;

/// macOS Java derives `user.home` from NSHomeDirectory(), which ignores `HOME`
/// but honours this variable.
pub const HOME_OVERRIDE: &str = "CFFIXED_USER_HOME";

/// Present once Rosetta is installed.
const ROSETTA: &str = "/Library/Apple/usr/libexec/oah/libRosettaRuntime";

pub const RUNELITE: App = App {
    name: runelite::APP,
    check: &verify_runelite,
    is_outdated: &|copy, original| copies::older_build(copy, original, RUNELITE_EXE),
};

const OLD_SCHOOL: App = App {
    name: "osclient.app",
    check: &verify_old_school,
    is_outdated: &|copy, original| copies::other_program(copy, original, OLD_SCHOOL_EXE),
};

/// The real launcher.
pub struct SystemLauncher {
    /// Lodestone's own folder.
    dir: PathBuf,
    hdos: Hdos,
    turns: Turns,
    web: Box<dyn Web>,
    /// Of a RuneLite.app that was never started.
    check: fn(&Path) -> Result<(), VerifyError>,
    app: App<'static>,
    /// The RuneLite.apps that macOS knows, the preferred one first.
    installed: Box<dyn Fn() -> Vec<PathBuf> + Send>,
}

impl SystemLauncher {
    pub fn new(dir: PathBuf, web: impl Web + 'static) -> Self {
        Self {
            hdos: Hdos::new(dir.join("hdos")),
            turns: Turns::default(),
            dir,
            web: Box::new(web),
            check: verify_runelite_original,
            app: RUNELITE,
            installed: Box::new(launch_services_lookup),
        }
    }

    fn characters(&self) -> PathBuf {
        self.dir.join("characters")
    }

    fn character(&self, id: &str) -> PathBuf {
        self.characters().join(copies::folder_name(id))
    }

    fn runelite_dir(&self) -> PathBuf {
        self.dir.join("runelite")
    }

    fn getting<'a>(&'a self, dir: &'a Path) -> Getting<'a> {
        Getting {
            web: self.web.as_ref(),
            dir,
            check: self.check,
            is_arm: runelite::is_arm(),
        }
    }

    /// The user's own RuneLite.app itself, or a copy of the official one in
    /// `folder`.
    fn runelite_app(
        &self,
        own: Option<&Path>,
        folder: &Path,
        tell: &dyn Fn(Step),
    ) -> Result<PathBuf, LaunchError> {
        if let Some(own) = own {
            // A deliberate choice that does not work is an error, not a hint.
            return if has_runelite_exe(own) {
                Ok(own.to_path_buf())
            } else {
                Err(LaunchError::InvalidRuneLiteOverride)
            };
        }
        match self.getting(&self.runelite_dir()).ensure(now(), tell) {
            Ok(original) => copies::ready(&self.app, &original, folder),
            // Not when what was downloaded is wrong.
            Err(
                e @ (RuneLiteError::Download(_)
                | RuneLiteError::Malformed(_)
                | RuneLiteError::NoChecksum(_)
                | RuneLiteError::Io(_)),
            ) => {
                let Some(app) = outside(&self.dir, (self.installed)()) else {
                    return Err(e.into());
                };
                log::note("getting RuneLite", &e);
                tell(Step::Note(
                    "Couldn't download RuneLite; using the installed RuneLite.app".into(),
                ));
                Ok(app)
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl Launcher for SystemLauncher {
    fn runelite(
        &self,
        which: RuneLite,
        id: &LaunchIdentity,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        let folder = self.character(&id.character_id);
        let turn = self.turns.next(which.home, tell);
        let app = self.runelite_app(which.app, &folder, tell)?;
        let steps = RealSteps(which.way, Cell::new(Some(turn)));
        launch_runelite_with(&steps, &app, which.home, id)
    }

    fn configure_runelite(
        &self,
        app_override: Option<&Path>,
        home: &Path,
        tell: &dyn Fn(Step),
    ) -> Result<(), LaunchError> {
        let folder = self.runelite_dir().join("options");
        let app = self.runelite_app(app_override, &folder, tell)?;
        configure_runelite_with(&RealSteps(Way::PLAIN, Cell::default()), &app, home)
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
        let dir = self.dir.join("hdos");
        let java = install::ensure_java(web, &dir, &java_url(runelite::is_arm()), now(), tell)
            .map_err(HdosError::from)?;
        let copy = hdos_copy(&dir, &java, home, &self.character(&id.character_id))?;
        let java = copy.join(hdos_app::PROGRAM);
        self.hdos.start(&java, &jar, home, id, way, tell)
    }

    fn clear_leftovers(&self, home: &Path) {
        self.hdos.clear_leftovers(home);
    }

    fn rs3(&self, app: &Path, id: &LaunchIdentity, way: Way) -> Result<Running, LaunchError> {
        let folder = self.character(&id.character_id);
        launch_rs3_with(
            &RealSteps(way, Cell::default()),
            app,
            &folder,
            id,
            way.world,
        )
    }

    fn old_school(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        way: Way,
    ) -> Result<Running, LaunchError> {
        if !app.join(OLD_SCHOOL_EXE).is_file() {
            return Err(LaunchError::OldSchoolNotInstalled);
        }
        verify_old_school(app)?;
        // Jagex only makes it for Intel.
        if cfg!(target_arch = "aarch64") && !Path::new(ROSETTA).exists() {
            return Err(LaunchError::NeedsRosetta);
        }
        let copy = copies::ready(&OLD_SCHOOL, app, &self.character(&id.character_id))?;
        way.start(old_school_command(&copy, id))
    }

    fn find_runelite(&self, app_override: Option<&Path>) -> Option<PathBuf> {
        let app = app_override.map_or_else(
            || runelite::original(&self.runelite_dir()),
            Path::to_path_buf,
        );
        has_runelite_exe(&app).then_some(app)
    }

    fn update_runelite(&self, at_once: bool, tell: &dyn Fn(Step)) -> Result<(), LaunchError> {
        Ok(self
            .getting(&self.runelite_dir())
            .update_ahead(at_once, now(), tell)?)
    }

    fn runelite_version(&self) -> Option<String> {
        runelite::installed_version(&self.runelite_dir())
    }

    fn keep_copies_of(&self, character_ids: &[String]) {
        copies::keep_only(&self.characters(), character_ids);
    }
}

/// Opens RuneLite's own settings, without a login. Its program would save them
/// inside its app, where no copy finds them, and which macOS can refuse. Its
/// Java saves them in the home folder, as on the other systems.
fn configure_runelite_with(
    steps: &dyn LaunchSteps,
    app: &Path,
    home: &Path,
) -> Result<(), LaunchError> {
    steps.verify_runelite(app)?;
    steps.check_vmargs(app)?;
    // RuneLite reads those first, so a choice here could do nothing.
    if options::check_own(&app.join(SETTINGS_REL))? {
        return Err(VerifyError::OwnSettings.into());
    }
    steps.create_home(home)?;
    let resources = app.join("Contents/Resources");
    let mut cmd = at_home(clean_command(resources.join("jre/bin/java")), home);
    cmd.arg("-Xdock:name=RuneLite").arg("-cp");
    cmd.arg(resources.join("RuneLite.jar"));
    cmd.args(["net.runelite.launcher.Launcher", "--configure"]);
    steps.spawn(cmd).map(drop)
}

/// `options` are the arguments for what the user chose in RuneLite's settings.
fn runelite_command(app: &Path, home: &Path, id: &LaunchIdentity, options: &[String]) -> Command {
    let mut cmd = at_home(base_command(app.join(RUNELITE_EXE), id), home);
    cmd.args(options);
    // RuneLite's launcher passes this only to the game, and would itself need
    // it from the start.
    if options.iter().any(|option| option.ends_with(options::IPV4)) {
        let both = format!("{} {}", options::NO_ATTACH, options::IPV4);
        cmd.env("_JAVA_OPTIONS", both);
    }
    cmd
}

fn at_home(mut cmd: Command, home: &Path) -> Command {
    cmd.env("HOME", home);
    cmd.env(HOME_OVERRIDE, home);
    // No other program may look inside it for the login. RuneLite passes this
    // to the game itself, but at first not to its own launcher.
    cmd.env("_JAVA_OPTIONS", options::NO_ATTACH);
    // RuneLite's launcher uses `settings.json` in the folder it starts in, or
    // in the home folder when that is on a disk that can't be written to, such
    // as `/`. RuneLite's own program goes to its app first.
    cmd.current_dir("/");
    cmd
}

/// It knows where its game is, so it gets nothing but the login.
fn old_school_command(app: &Path, id: &LaunchIdentity) -> Command {
    let mut cmd = base_command(app.join(OLD_SCHOOL_EXE), id);
    cmd.env_remove(HOME_OVERRIDE);
    cmd
}

/// The character's own HDOS.app, around the checked `java`.
pub fn hdos_copy(
    dir: &Path,
    java: &Path,
    home: &Path,
    folder: &Path,
) -> Result<PathBuf, LaunchError> {
    // The program is some folders below the one of its Java.
    let inside = Path::new(super::JAVA_PROGRAM).components().count();
    let java = java.ancestors().nth(inside).unwrap_or(java);
    let original = hdos_app::original(dir, java, home).map_err(LaunchError::Copy)?;
    let record = folder.join("hdos.json");
    let known = std::fs::read(&record).ok();
    let known: Option<Files> = known.and_then(|text| serde_json::from_slice(&text).ok());
    let is_new = AtomicBool::new(false);
    // Nobody signed the app as a whole, so every file has to be the same.
    let check = |copy: &Path| {
        let files = hash_folder(copy).ok();
        if files.as_ref() == Some(&original.files) {
            is_new.store(known != files, Ordering::Relaxed);
            return Ok(());
        }
        // One that is open can't follow a newer Java or icon yet.
        if files.is_some() && files == known && copies::is_in_use(copy) {
            return Ok(());
        }
        Err(VerifyError::BadSignature {
            app: copy.into(),
            detail: "its files were changed".into(),
        })
    };
    let app = App {
        name: hdos_app::APP,
        check: &check,
        // Then it is another one, which the check sees.
        is_outdated: &|_, _| false,
    };
    let copy = copies::ready(&app, &original.app, folder)?;
    if is_new.into_inner()
        && let Err(e) = write_record(&record, &original.files)
    {
        log::note("remembering what is in a copy of HDOS", &e);
    }
    Ok(copy)
}

fn write_record(at: &Path, files: &Files) -> std::io::Result<()> {
    crate::files::replace(at, &serde_json::to_vec(files)?)
}

/// Adoptium's name for a Mac with this processor.
pub fn java_url(is_arm: bool) -> String {
    release::java_release_url("mac", if is_arm { "aarch64" } else { "x64" })
}

/// Asks Launch Services where RuneLite is installed.
fn launch_services_lookup() -> Vec<PathBuf> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;

    let ws = NSWorkspace::sharedWorkspace();
    let urls = ws.URLsForApplicationsWithBundleIdentifier(&NSString::from_str(RUNELITE_BUNDLE_ID));
    let paths = urls.iter().filter_map(|url| url.path());
    paths.map(|path| path.to_string().into()).collect()
}

/// The first one that isn't one of our own copies, which macOS finds too.
fn outside(dir: &Path, apps: Vec<PathBuf>) -> Option<PathBuf> {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let dir = real(dir);
    apps.into_iter().find(|app| {
        let is_ours = |app: PathBuf| dir.as_ref().is_some_and(|dir| app.starts_with(dir));
        has_runelite_exe(app) && !real(app).is_none_or(is_ours)
    })
}

fn has_runelite_exe(app: &Path) -> bool {
    app.join(RUNELITE_EXE).is_file()
}

/// The side-effecting steps of a launch. Production uses [`RealSteps`]; tests
/// substitute a recorder to pin the order: every check runs before the spawn.
trait LaunchSteps {
    fn verify_runelite(&self, app: &Path) -> Result<(), VerifyError>;
    fn check_vmargs(&self, app: &Path) -> Result<(), VerifyError>;
    fn create_home(&self, home: &Path) -> Result<(), LaunchError>;
    /// Gives them as arguments.
    fn check_settings(&self, app: &Path, home: &Path) -> Result<Vec<String>, VerifyError>;
    fn verify_rs3(&self, app: &Path) -> Result<(), VerifyError>;
    fn spawn(&self, cmd: Command) -> Result<Running, LaunchError>;
}

/// The turn is over when the program ends.
struct RealSteps<'a>(Way<'a>, Cell<Option<Turn>>);

impl LaunchSteps for RealSteps<'_> {
    fn verify_runelite(&self, app: &Path) -> Result<(), VerifyError> {
        // A copy was already checked more strictly.
        verify_own_runelite(app)
    }
    fn check_vmargs(&self, app: &Path) -> Result<(), VerifyError> {
        check_runelite_vmargs(app)
    }
    fn create_home(&self, home: &Path) -> Result<(), LaunchError> {
        std::fs::create_dir_all(home).map_err(|e| LaunchError::Spawn(e.kind().to_string()))
    }
    fn check_settings(&self, app: &Path, home: &Path) -> Result<Vec<String>, VerifyError> {
        // An app with choices of its own uses only those.
        if options::check_own(&app.join(SETTINGS_REL))? {
            return Ok(vec![]);
        }
        options::arguments(home, self.0.wrapper)
    }
    fn verify_rs3(&self, app: &Path) -> Result<(), VerifyError> {
        verify_rs3(app)
    }
    fn spawn(&self, cmd: Command) -> Result<Running, LaunchError> {
        let turn = self.1.take();
        self.0.start_then(cmd, move || drop(turn))
    }
}

fn launch_runelite_with(
    steps: &dyn LaunchSteps,
    app: &Path,
    home: &Path,
    id: &LaunchIdentity,
) -> Result<Running, LaunchError> {
    steps.verify_runelite(app)?;
    steps.check_vmargs(app)?;
    steps.create_home(home)?;
    let options = steps.check_settings(app, home)?;
    steps.spawn(runelite_command(app, home, id, &options))
}

/// `folder` is for the character's own app of the game.
fn launch_rs3_with(
    steps: &dyn LaunchSteps,
    app: &Path,
    folder: &Path,
    id: &LaunchIdentity,
    world: World,
) -> Result<Running, LaunchError> {
    if !app.join(RS3_EXE).is_file() {
        return Err(LaunchError::Rs3NotInstalled);
    }
    steps.verify_rs3(app)?;
    let us = std::env::current_exe().map_err(|e| LaunchError::Spawn(e.kind().to_string()))?;
    steps.spawn(rs3_game::command(&us, app, folder, id, world))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::clients::download::tests::FakeWeb;
    use crate::clients::launch::tests::{env_of, id};
    use crate::platform::macos::copies::tests::signature;
    use crate::platform::macos::runelite::tests::{DMG_URL, first, publish};
    use crate::platform::macos::verify::CONFIG_REL;

    #[test]
    fn runelite_command_env_and_home() {
        let cmd = runelite_command(
            Path::new("/Apps/RuneLite.app"),
            Path::new("/h/rl"),
            &id(),
            &[],
        );
        assert!(
            cmd.get_program()
                .to_string_lossy()
                .ends_with("RuneLite.app/Contents/MacOS/RuneLite")
        );
        assert_eq!(cmd.get_args().count(), 0);
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
        assert_eq!(env_of(&cmd, "JX_CHARACTER_ID"), Some(Some("char-9".into())));
        assert_eq!(
            env_of(&cmd, "JX_DISPLAY_NAME"),
            Some(Some("Lone Pine".into()))
        );
        assert_eq!(env_of(&cmd, "HOME"), Some(Some("/h/rl".into())));
        assert_eq!(
            env_of(&cmd, "CFFIXED_USER_HOME"),
            Some(Some("/h/rl".into()))
        );
        // From the very first start, when RuneLite hasn't written it in its
        // own config yet.
        assert_eq!(
            env_of(&cmd, "_JAVA_OPTIONS"),
            Some(Some("-XX:+DisableAttachMechanism".into()))
        );
    }

    #[test]
    fn old_school_gets_the_login_and_no_arguments() {
        let cmd = old_school_command(Path::new("/g/osclient.app"), &id());
        assert!(cmd.get_program().to_string_lossy().ends_with("/osclient"));
        assert_eq!(cmd.get_args().count(), 0);
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
        assert_eq!(env_of(&cmd, HOME_OVERRIDE), Some(None));
        let missing = Setup::new(vec![])
            .launcher
            .old_school(Path::new("/none"), &id(), Way::PLAIN);
        assert!(matches!(missing, Err(LaunchError::OldSchoolNotInstalled)));
    }

    use std::cell::RefCell;

    struct Recorder {
        log: RefCell<Vec<&'static str>>,
        fail_at: Option<&'static str>,
        spawned: RefCell<Option<Command>>,
    }

    impl Recorder {
        fn new(fail_at: Option<&'static str>) -> Self {
            Recorder {
                log: RefCell::new(Vec::new()),
                fail_at,
                spawned: RefCell::default(),
            }
        }
        fn step(&self, name: &'static str) -> Result<(), VerifyError> {
            self.log.borrow_mut().push(name);
            if self.fail_at == Some(name) {
                Err(VerifyError::ConfigUnreadable(name.into()))
            } else {
                Ok(())
            }
        }
    }

    impl LaunchSteps for Recorder {
        fn verify_runelite(&self, _: &Path) -> Result<(), VerifyError> {
            self.step("verify")
        }
        fn check_vmargs(&self, _: &Path) -> Result<(), VerifyError> {
            self.step("vmargs")
        }
        fn create_home(&self, _: &Path) -> Result<(), LaunchError> {
            self.log.borrow_mut().push("mkdir");
            Ok(())
        }
        fn check_settings(&self, _: &Path, _: &Path) -> Result<Vec<String>, VerifyError> {
            self.step("settings")?;
            Ok(vec!["--scale=2".into()])
        }
        fn verify_rs3(&self, _: &Path) -> Result<(), VerifyError> {
            self.step("verify_rs3")
        }
        fn spawn(&self, cmd: Command) -> Result<Running, LaunchError> {
            self.log.borrow_mut().push("spawn");
            *self.spawned.borrow_mut() = Some(cmd);
            Ok(Running::fake().1)
        }
    }

    #[test]
    fn runelite_steps_run_in_order_then_spawn() {
        let r = Recorder::new(None);
        launch_runelite_with(&r, Path::new("/a"), Path::new("/h"), &id()).unwrap();
        assert_eq!(
            *r.log.borrow(),
            ["verify", "vmargs", "mkdir", "settings", "spawn"]
        );
        let started = r.spawned.take().unwrap();
        assert_eq!(started.get_args().collect::<Vec<_>>(), ["--scale=2"]);
    }

    #[test]
    fn any_failing_runelite_check_prevents_spawn() {
        for (fail, ran) in [
            ("verify", vec!["verify"]),
            ("vmargs", vec!["verify", "vmargs"]),
            ("settings", vec!["verify", "vmargs", "mkdir", "settings"]),
        ] {
            let r = Recorder::new(Some(fail));
            let res = launch_runelite_with(&r, Path::new("/a"), Path::new("/h"), &id());
            assert!(matches!(res, Err(LaunchError::Verify(_))), "{fail}");
            assert_eq!(*r.log.borrow(), ran, "{fail}");
        }
    }

    #[test]
    fn the_settings_of_runelite_open_only_after_its_checks() {
        for (fail, ran) in [
            (None, vec!["verify", "vmargs", "mkdir", "spawn"]),
            (Some("verify"), vec!["verify"]),
            (Some("vmargs"), vec!["verify", "vmargs"]),
        ] {
            let r = Recorder::new(fail);
            let res = configure_runelite_with(&r, Path::new("/a"), Path::new("/h"));
            assert_eq!(res.is_ok(), fail.is_none(), "{fail:?}");
            assert_eq!(*r.log.borrow(), ran, "{fail:?}");
            // Not its program, which saves them inside the app.
            if let Some(started) = r.spawned.take() {
                let java = "/a/Contents/Resources/jre/bin/java";
                assert_eq!(started.get_program(), java);
                assert_eq!(started.get_args().last().unwrap(), "--configure");
                assert_eq!(started.get_current_dir(), Some(Path::new("/")));
                assert_eq!(env_of(&started, "HOME"), Some(Some("/h".into())));
            }
        }
    }

    const AFTER_UPDATE: &str = r#"{"lastUpdateAttemptTime":1767000000000,"lastUpdateHash":"ab",
        "lastUpdateAttemptNum":1,"debug":false,"nodiffs":false,"skipTlsVerification":false,
        "noupdates":false,"safemode":false,"ipv4":false,"clientArguments":[],"jvmArguments":[],
        "hardwareAccelerationMode":"AUTO","launchMode":"AUTO"}"#;

    #[test]
    fn an_app_with_choices_of_its_own_says_so_instead_of_opening_others() {
        let app = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(app.path().join("Contents/Resources")).unwrap();
        let open = || {
            let r = Recorder::new(None);
            let res = configure_runelite_with(&r, app.path(), Path::new("/h"));
            (res, r.spawned.take().is_some())
        };
        assert!(matches!(open(), (Ok(()), true)));
        // After an update of RuneLite that failed.
        std::fs::write(app.path().join(SETTINGS_REL), AFTER_UPDATE).unwrap();
        assert!(matches!(open(), (Ok(()), true)));
        std::fs::write(app.path().join(SETTINGS_REL), r#"{"safemode":true}"#).unwrap();
        let refused = Err(LaunchError::Verify(VerifyError::OwnSettings));
        assert_eq!(
            format!("{:?}", open()),
            format!("{:?}", (refused as Result<(), _>, false))
        );
    }

    #[test]
    fn an_app_with_choices_of_its_own_gets_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let (app, home) = (dir.path().join("app"), dir.path().join("home"));
        std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        std::fs::create_dir_all(options::folder(&home)).unwrap();
        let chosen = options::folder(&home).join("settings.json");
        std::fs::write(chosen, r#"{"scale":2,"ipv4":true}"#).unwrap();
        let options = || RealSteps(Way::PLAIN, Cell::default()).check_settings(&app, &home);
        let ipv4 = "--J=-Djava.net.preferIPv4Stack=true";
        assert_eq!(options().unwrap(), ["--scale=2", ipv4]);
        // RuneLite's launcher itself needs it too.
        let cmd = runelite_command(&app, &home, &id(), &options().unwrap());
        let java = "-XX:+DisableAttachMechanism -Djava.net.preferIPv4Stack=true";
        assert_eq!(env_of(&cmd, "_JAVA_OPTIONS"), Some(Some(java.into())));

        std::fs::write(app.join(SETTINGS_REL), AFTER_UPDATE).unwrap();
        assert_eq!(options().unwrap(), ["--scale=2", ipv4]);
        std::fs::write(app.join(SETTINGS_REL), r#"{"scale":1}"#).unwrap();
        assert!(options().unwrap().is_empty());
        std::fs::write(app.join(SETTINGS_REL), r#"{"debug":true}"#).unwrap();
        assert!(options().is_err());
    }

    #[test]
    fn rs3_verifies_before_spawn_and_refusal_blocks_it() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Contents/MacOS")).unwrap();
        std::fs::write(d.path().join(RS3_EXE), b"").unwrap();
        let ok = Recorder::new(None);
        launch_rs3_with(&ok, d.path(), d.path(), &id(), World::Live).unwrap();
        assert_eq!(*ok.log.borrow(), ["verify_rs3", "spawn"]);
        let bad = Recorder::new(Some("verify_rs3"));
        assert!(launch_rs3_with(&bad, d.path(), d.path(), &id(), World::Live).is_err());
        assert_eq!(*bad.log.borrow(), ["verify_rs3"]);
    }

    /// A folder that looks like RuneLite.app to the look-up.
    fn runelite_at(app: PathBuf) -> PathBuf {
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join(RUNELITE_EXE), b"").unwrap();
        app
    }

    struct Setup {
        dir: tempfile::TempDir,
        web: Arc<FakeWeb>,
        launcher: SystemLauncher,
        notes: RefCell<Vec<String>>,
    }

    impl Setup {
        /// With this RuneLite in Applications.
        fn new(installed: Vec<PathBuf>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let web = Arc::new(FakeWeb::default());
            let launcher = SystemLauncher {
                hdos: Hdos::new(dir.path().join("Lodestone/hdos")),
                turns: Turns::default(),
                dir: dir.path().join("Lodestone"),
                web: Box::new(web.clone()),
                check: signature,
                app: App {
                    check: &signature,
                    ..RUNELITE
                },
                installed: Box::new(move || installed.clone()),
            };
            Self {
                dir,
                web,
                launcher,
                notes: RefCell::default(),
            }
        }

        fn app(&self, own: Option<&Path>) -> Result<PathBuf, LaunchError> {
            let folder = self.launcher.character("12");
            self.launcher.runelite_app(own, &folder, &|step| {
                if let Step::Note(text) = step {
                    self.notes.borrow_mut().push(text);
                }
            })
        }
    }

    #[test]
    fn a_character_starts_its_own_copy() {
        let s = Setup::new(vec![]);
        publish(&s.web, "2.8.1", first());
        let copy = s.app(None).unwrap();
        assert_eq!(copy, s.launcher.dir.join("characters/12/RuneLite.app"));
        let original = s.launcher.dir.join("runelite/original/RuneLite.app");
        // The one in the test has no program.
        assert_eq!(s.launcher.find_runelite(None), None);
        let original = runelite_at(original);
        assert_eq!(s.launcher.find_runelite(None), Some(original));
        assert_eq!(s.launcher.runelite_version().as_deref(), Some("2.8.1"));
        s.launcher.keep_copies_of(&["12".into()]);
        assert!(copy.exists());
        s.launcher.keep_copies_of(&["13".into()]);
        assert!(!copy.exists());
    }

    #[test]
    fn the_lookup_skips_our_own_copies() {
        let d = tempfile::tempdir().unwrap();
        let ours = d.path().join("Lodestone");
        let copy = runelite_at(ours.join("characters/1/RuneLite.app"));
        let other = runelite_at(d.path().join("Applications/RuneLite.app"));
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&ours, &link).unwrap();
        let through_link = link.join("characters/1/RuneLite.app");
        let gone = d.path().join("gone/RuneLite.app");
        let all = vec![copy.clone(), through_link, gone, other.clone()];
        for dir in [&ours, &link] {
            assert_eq!(outside(dir, all.clone()), Some(other.clone()));
        }
        assert_eq!(outside(&ours, vec![copy]), None);
    }

    #[test]
    fn an_own_app_is_started_itself() {
        let s = Setup::new(vec![]);
        let own = runelite_at(s.dir.path().join("Mine.app"));
        assert_eq!(s.app(Some(&own)).unwrap(), own);
        assert!(s.web.take_calls().is_empty());
        assert!(!s.launcher.dir.exists());
        // One that doesn't work is an error: nothing else starts instead.
        let bad = s.app(Some(s.dir.path()));
        assert!(matches!(bad, Err(LaunchError::InvalidRuneLiteOverride)));
        assert!(s.web.take_calls().is_empty());
    }

    #[test]
    fn without_a_download_the_installed_app_is_used_with_a_note() {
        let apps = tempfile::tempdir().unwrap();
        let found = runelite_at(apps.path().join("RuneLite.app"));
        let s = Setup::new(vec![found.clone()]);
        assert_eq!(s.app(None).unwrap(), found);
        let note = "Couldn't download RuneLite; using the installed RuneLite.app";
        assert_eq!(*s.notes.borrow(), [note]);

        // A release without a .dmg, too.
        let s = Setup::new(vec![found.clone()]);
        let release = crate::clients::runelite::release::tests::runelite_json("0", 1, "2.8.2");
        let address = crate::clients::runelite::release::RUNELITE_RELEASE_URL;
        s.web.set(address, release.to_string());
        assert_eq!(s.app(None).unwrap(), found);
        assert_eq!(*s.notes.borrow(), [note]);

        let none = Setup::new(vec![]).app(None);
        assert!(matches!(
            none,
            Err(LaunchError::RuneLite(RuneLiteError::Download(_)))
        ));
    }

    #[test]
    fn a_wrong_checksum_does_not_fall_back() {
        let apps = tempfile::tempdir().unwrap();
        let s = Setup::new(vec![runelite_at(apps.path().join("RuneLite.app"))]);
        publish(&s.web, "2.8.1", first());
        s.web.set(DMG_URL, "something else");
        let refused = s.app(None);
        assert!(matches!(
            refused,
            Err(LaunchError::RuneLite(RuneLiteError::WrongChecksum(_)))
        ));
        assert!(s.notes.borrow().is_empty());
    }

    #[test]
    fn a_forbidden_java_option_in_a_copy_is_refused_and_stays() {
        let mut s = Setup::new(vec![]);
        // RuneLite may change this file, so its signature check allows that.
        s.launcher.app.check = &|_| Ok(());
        publish(&s.web, "2.8.1", first());
        let config = s.app(None).unwrap().join(CONFIG_REL);
        let text = r#"{"vmArgs":["-javaagent:/tmp/x.jar"]}"#;
        std::fs::write(&config, text).unwrap();
        for _ in 0..2 {
            let copy = s.app(None).unwrap();
            let refused = check_runelite_vmargs(&copy);
            assert!(matches!(refused, Err(VerifyError::ForbiddenVmArg { .. })));
        }
        assert_eq!(std::fs::read_to_string(config).unwrap(), text);
    }

    #[test]
    fn launch_rs3_not_installed() {
        let app = Path::new("/nonexistent/RuneScape.app");
        let s = Setup::new(vec![]);
        let refused = s.launcher.rs3(app, &id(), Way::PLAIN);
        assert!(matches!(refused, Err(LaunchError::Rs3NotInstalled)));
    }
}
