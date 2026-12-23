//! Launching RuneLite.app and RuneScape.app: every check runs before the
//! game is started.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::consts::{OLD_SCHOOL_EXE, RS3_EXE, RUNELITE_BUNDLE_ID, RUNELITE_EXE};
use super::verify::{
    check_runelite_launcher_settings, check_runelite_vmargs, verify_old_school, verify_rs3,
    verify_runelite,
};
use crate::auth::consts::RS3_CONFIG_URI;
use crate::clients::launch::{
    LaunchError, LaunchIdentity, Running, base_command, clean_command, spawn_detached,
};
use crate::clients::wrapper::Wrapper;
use crate::clients::{Launcher, RuneLite, Step};
use crate::verify::VerifyError;

/// macOS Java derives `user.home` from NSHomeDirectory(), which ignores `HOME`
/// but honours this variable.
pub const HOME_OVERRIDE: &str = "CFFIXED_USER_HOME";

/// Present once Rosetta is installed.
const ROSETTA: &str = "/Library/Apple/usr/libexec/oah/libRosettaRuntime";

/// The real launcher.
pub struct SystemLauncher;

impl Launcher for SystemLauncher {
    fn runelite(
        &self,
        which: RuneLite,
        id: &LaunchIdentity,
        _tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError> {
        launch_runelite(which, id)
    }

    fn configure_runelite(
        &self,
        app_override: Option<&Path>,
        home: &Path,
        _tell: &dyn Fn(Step),
    ) -> Result<(), LaunchError> {
        let app = find_runelite(app_override)?;
        let steps = RealSteps(&Wrapper::default());
        steps.verify_runelite(&app)?;
        steps.check_vmargs(&app)?;
        steps.create_home(home)?;
        let mut cmd = at_home(clean_command(app.join(RUNELITE_EXE)), home);
        cmd.arg("--configure");
        steps.spawn(cmd).map(drop)
    }

    fn rs3(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        wrapper: &Wrapper,
    ) -> Result<Running, LaunchError> {
        launch_rs3(app, id, wrapper)
    }

    fn old_school(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        wrapper: &Wrapper,
    ) -> Result<Running, LaunchError> {
        if !app.join(OLD_SCHOOL_EXE).is_file() {
            return Err(LaunchError::OldSchoolNotInstalled);
        }
        verify_old_school(app)?;
        // Jagex only makes it for Intel.
        if cfg!(target_arch = "aarch64") && !Path::new(ROSETTA).exists() {
            return Err(LaunchError::NeedsRosetta);
        }
        spawn_detached(wrapper.around(old_school_command(app, id)))
    }

    fn find_runelite(&self, app_override: Option<&Path>) -> Option<PathBuf> {
        find_runelite(app_override).ok()
    }
}

pub fn runelite_command(app: &Path, home: &Path, id: &LaunchIdentity) -> Command {
    at_home(base_command(app.join(RUNELITE_EXE), id), home)
}

fn at_home(mut cmd: Command, home: &Path) -> Command {
    cmd.env("HOME", home);
    cmd.env(HOME_OVERRIDE, home);
    // RuneLite's launcher reads `settings.json` from the folder it starts in.
    // `/` can't be written to, so nobody can put one there, and the launcher
    // then uses the one in the home folder, which `verify` has checked.
    cmd.current_dir("/");
    cmd
}

pub fn rs3_command(app: &Path, id: &LaunchIdentity) -> Command {
    let mut cmd = base_command(app.join(RS3_EXE), id);
    // Only RuneLite gets one.
    cmd.env_remove(HOME_OVERRIDE);
    cmd.args(["--configURI", RS3_CONFIG_URI]);
    cmd
}

/// It knows where its game is, so it gets nothing but the login.
fn old_school_command(app: &Path, id: &LaunchIdentity) -> Command {
    let mut cmd = base_command(app.join(OLD_SCHOOL_EXE), id);
    cmd.env_remove(HOME_OVERRIDE);
    cmd
}

/// Ask Launch Services where RuneLite is installed.
fn launch_services_lookup() -> Option<PathBuf> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;

    let ws = NSWorkspace::sharedWorkspace();
    let url = ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(RUNELITE_BUNDLE_ID))?;
    let path = url.path()?;
    Some(PathBuf::from(OsString::from(path.to_string())))
}

fn has_runelite_exe(app: &Path) -> bool {
    app.join(RUNELITE_EXE).is_file()
}

pub fn find_runelite_with(
    override_path: Option<&Path>,
    lookup: impl Fn() -> Option<PathBuf>,
) -> Result<PathBuf, LaunchError> {
    if let Some(p) = override_path {
        // A deliberate choice that does not work is an error, not a hint.
        return if has_runelite_exe(p) {
            Ok(p.to_path_buf())
        } else {
            Err(LaunchError::InvalidRuneLiteOverride)
        };
    }
    lookup()
        .filter(|p| has_runelite_exe(p))
        .ok_or(LaunchError::RuneLiteNotFound)
}

pub fn find_runelite(override_path: Option<&Path>) -> Result<PathBuf, LaunchError> {
    find_runelite_with(override_path, launch_services_lookup)
}

/// The side-effecting steps of a launch. Production uses [`RealSteps`]; tests
/// substitute a recorder to pin the order: every check runs before the spawn.
trait LaunchSteps {
    fn verify_runelite(&self, app: &Path) -> Result<(), VerifyError>;
    fn check_vmargs(&self, app: &Path) -> Result<(), VerifyError>;
    fn create_home(&self, home: &Path) -> Result<(), LaunchError>;
    fn check_settings(&self, home: &Path) -> Result<(), VerifyError>;
    fn verify_rs3(&self, app: &Path) -> Result<(), VerifyError>;
    fn spawn(&self, cmd: Command) -> Result<Running, LaunchError>;
}

struct RealSteps<'a>(&'a Wrapper);

impl LaunchSteps for RealSteps<'_> {
    fn verify_runelite(&self, app: &Path) -> Result<(), VerifyError> {
        verify_runelite(app)
    }
    fn check_vmargs(&self, app: &Path) -> Result<(), VerifyError> {
        check_runelite_vmargs(app)
    }
    fn create_home(&self, home: &Path) -> Result<(), LaunchError> {
        std::fs::create_dir_all(home).map_err(|e| LaunchError::Spawn(e.kind().to_string()))
    }
    fn check_settings(&self, home: &Path) -> Result<(), VerifyError> {
        check_runelite_launcher_settings(home)
    }
    fn verify_rs3(&self, app: &Path) -> Result<(), VerifyError> {
        verify_rs3(app)
    }
    fn spawn(&self, cmd: Command) -> Result<Running, LaunchError> {
        spawn_detached(self.0.around(cmd))
    }
}

fn launch_runelite(which: RuneLite, id: &LaunchIdentity) -> Result<Running, LaunchError> {
    let app = find_runelite(which.app)?;
    launch_runelite_with(&RealSteps(which.wrapper), &app, which.home, id)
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
    steps.check_settings(home)?;
    steps.spawn(runelite_command(app, home, id))
}

pub fn launch_rs3(
    app: &Path,
    id: &LaunchIdentity,
    wrapper: &Wrapper,
) -> Result<Running, LaunchError> {
    launch_rs3_with(&RealSteps(wrapper), app, id)
}

fn launch_rs3_with(
    steps: &dyn LaunchSteps,
    app: &Path,
    id: &LaunchIdentity,
) -> Result<Running, LaunchError> {
    if !app.join(RS3_EXE).is_file() {
        return Err(LaunchError::Rs3NotInstalled);
    }
    steps.verify_rs3(app)?;
    steps.spawn(rs3_command(app, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::launch::tests::{env_of, id};

    #[test]
    fn runelite_command_env_and_home() {
        let cmd = runelite_command(Path::new("/Apps/RuneLite.app"), Path::new("/h/rl"), &id());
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
    }

    #[test]
    fn old_school_gets_the_login_and_no_arguments() {
        let cmd = old_school_command(Path::new("/g/osclient.app"), &id());
        assert!(cmd.get_program().to_string_lossy().ends_with("/osclient"));
        assert_eq!(cmd.get_args().count(), 0);
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
        assert_eq!(env_of(&cmd, HOME_OVERRIDE), Some(None));
        let missing = SystemLauncher.old_school(Path::new("/none"), &id(), &Wrapper::default());
        assert!(matches!(missing, Err(LaunchError::OldSchoolNotInstalled)));
    }

    #[test]
    fn rs3_command_args() {
        let cmd = rs3_command(Path::new("/Apps/RuneScape.app"), &id());
        assert!(
            cmd.get_program()
                .to_string_lossy()
                .ends_with("Contents/MacOS/RuneScape")
        );
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            [
                "--configURI",
                "https://www.runescape.com/k=5/l=0/jav_config.ws"
            ]
        );
        assert_eq!(env_of(&cmd, "HOME"), None);
        assert_eq!(env_of(&cmd, "CFFIXED_USER_HOME"), Some(None));
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
    }

    use std::cell::RefCell;

    struct Recorder {
        log: RefCell<Vec<&'static str>>,
        fail_at: Option<&'static str>,
    }

    impl Recorder {
        fn new(fail_at: Option<&'static str>) -> Self {
            Recorder {
                log: RefCell::new(Vec::new()),
                fail_at,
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
        fn check_settings(&self, _: &Path) -> Result<(), VerifyError> {
            self.step("settings")
        }
        fn verify_rs3(&self, _: &Path) -> Result<(), VerifyError> {
            self.step("verify_rs3")
        }
        fn spawn(&self, _: Command) -> Result<Running, LaunchError> {
            self.log.borrow_mut().push("spawn");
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
    fn rs3_verifies_before_spawn_and_refusal_blocks_it() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Contents/MacOS")).unwrap();
        std::fs::write(d.path().join(RS3_EXE), b"").unwrap();
        let ok = Recorder::new(None);
        launch_rs3_with(&ok, d.path(), &id()).unwrap();
        assert_eq!(*ok.log.borrow(), ["verify_rs3", "spawn"]);
        let bad = Recorder::new(Some("verify_rs3"));
        assert!(launch_rs3_with(&bad, d.path(), &id()).is_err());
        assert_eq!(*bad.log.borrow(), ["verify_rs3"]);
    }

    #[test]
    fn invalid_override_is_an_error_not_a_fallback() {
        let d = tempfile::tempdir().unwrap();
        let good = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(good.path().join("Contents/MacOS")).unwrap();
        std::fs::write(good.path().join(RUNELITE_EXE), b"").unwrap();
        let err = find_runelite_with(Some(d.path()), || Some(good.path().to_path_buf()));
        assert!(matches!(err, Err(LaunchError::InvalidRuneLiteOverride)));
        assert_eq!(
            LaunchError::InvalidRuneLiteOverride.to_string(),
            "The chosen RuneLite.app is not valid"
        );
    }

    #[test]
    fn no_override_and_no_lookup_is_not_found() {
        assert!(matches!(
            find_runelite_with(None, || None),
            Err(LaunchError::RuneLiteNotFound)
        ));
    }

    #[test]
    fn find_runelite_override_wins_and_lookup_is_fallback() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        for d in [&a, &b] {
            std::fs::create_dir_all(d.path().join("Contents/MacOS")).unwrap();
            std::fs::write(d.path().join(RUNELITE_EXE), b"").unwrap();
        }
        let got = find_runelite_with(Some(a.path()), || Some(b.path().to_path_buf())).unwrap();
        assert_eq!(got, a.path());
        let got = find_runelite_with(None, || Some(b.path().to_path_buf())).unwrap();
        assert_eq!(got, b.path());
    }

    #[test]
    fn launch_rs3_not_installed() {
        assert!(matches!(
            launch_rs3(
                Path::new("/nonexistent/RuneScape.app"),
                &id(),
                &Wrapper::default()
            ),
            Err(LaunchError::Rs3NotInstalled)
        ));
    }
}
