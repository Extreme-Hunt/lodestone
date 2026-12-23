use std::path::Path;
use std::process::Command;

use super::DISCORD_LIBRARY;
use super::verify::{open_discord, open_jagex};
use crate::auth::consts::RS3_CONFIG_URI;
use crate::clients::launch::{LaunchError, LaunchIdentity, Running, base_command, spawn_detached};
use crate::clients::wrapper::Wrapper;

fn rs3_command(exe: &Path, id: &LaunchIdentity) -> Command {
    let mut cmd = base_command(exe, id);
    cmd.args(["--configURI", RS3_CONFIG_URI]);
    // Not Lodestone's own folder, which couldn't be removed while the game runs.
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd
}

pub fn start_rs3(
    exe: &Path,
    id: &LaunchIdentity,
    wrapper: &Wrapper,
) -> Result<Running, LaunchError> {
    if !exe.is_file() {
        return Err(LaunchError::Rs3NotInstalled);
    }
    let _held = open_jagex(exe)?;
    spawn_detached(wrapper.around(rs3_command(exe, id)))
}

/// It knows where its game is, so it gets nothing but the login.
fn old_school_command(exe: &Path, id: &LaunchIdentity) -> Command {
    let mut cmd = base_command(exe, id);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd
}

pub fn start_old_school(
    exe: &Path,
    id: &LaunchIdentity,
    wrapper: &Wrapper,
) -> Result<Running, LaunchError> {
    if !exe.is_file() {
        return Err(LaunchError::OldSchoolNotInstalled);
    }
    let _held = (
        open_jagex(exe)?,
        open_discord(&exe.with_file_name(DISCORD_LIBRARY))?,
    );
    spawn_detached(wrapper.around(old_school_command(exe, id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::launch::tests::{env_of, id};

    #[test]
    fn session_is_in_the_environment_and_not_in_the_arguments() {
        let cmd = rs3_command(Path::new("C:\\g\\RuneScape.exe"), &id());
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            [
                "--configURI",
                "https://www.runescape.com/k=5/l=0/jav_config.ws"
            ]
        );
        assert_eq!(cmd.get_current_dir(), Some(Path::new("C:\\g")));
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));

        let cmd = old_school_command(Path::new("C:\\g\\osclient.exe"), &id());
        assert_eq!(cmd.get_args().count(), 0);
        assert_eq!(cmd.get_current_dir(), Some(Path::new("C:\\g")));
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
    }

    #[test]
    fn missing_and_unsigned_programs_do_not_start() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("RuneScape.exe");
        assert!(matches!(
            start_rs3(&exe, &id(), &Wrapper::default()),
            Err(LaunchError::Rs3NotInstalled)
        ));
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        assert!(matches!(
            start_rs3(&exe, &id(), &Wrapper::default()),
            Err(LaunchError::Verify(_))
        ));
        assert!(matches!(
            start_old_school(&exe, &id(), &Wrapper::default()),
            Err(LaunchError::Verify(_))
        ));
        assert!(matches!(
            start_old_school(&dir.path().join("none.exe"), &id(), &Wrapper::default()),
            Err(LaunchError::OldSchoolNotInstalled)
        ));
    }
}
