//! Lodestone's own copy of RuneLite for systems where RuneLite can't be
//! checked by its signature: RuneLite's jar plus a Java to run it with.

pub mod archive;
pub mod install;
pub mod options;
pub mod release;

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::clients::download::DownloadError;
use crate::clients::launch::{LaunchIdentity, base_command, clean_command};
use crate::platform;
use crate::verify::VerifyError;
use install::Installed;

#[derive(Debug, thiserror::Error)]
pub enum RuneLiteError {
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error("{0} was published without a checksum, so it can't be checked")]
    NoChecksum(&'static str),
    #[error("unexpected release data for {0}")]
    Malformed(&'static str),
    #[error("{0} doesn't match its published checksum")]
    WrongChecksum(&'static str),
    #[error("unsafe path in the Java download: {0}")]
    UnsafePath(String),
    #[error("the Java download can't be unpacked: {0}")]
    Archive(String),
    #[error("the RuneLite home folder {0} — choose another one in Settings, under Old School")]
    Home(&'static str),
    #[error(
        "the RuneLite home folder {0} can't be used — check that its drive is connected and that you may write to it"
    )]
    HomeUnusable(PathBuf),
    #[error("your computer's user folder has letters in its name that Java can't read")]
    UnreadableUserFolder,
    #[error(
        "your own RuneLite jar isn't there — choose it again or use the official one, in Settings under Old School"
    )]
    OwnJarGone,
    #[error(
        "the folder or name of your own RuneLite jar has letters that Java can't read — move the jar or rename it"
    )]
    UnreadableOwnJar,
    #[error(transparent)]
    Options(#[from] VerifyError),
    #[error("disk problem: {0}")]
    Io(#[from] std::io::Error),
}

impl RuneLiteError {
    /// A short class for why an update did not happen.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Download(DownloadError::Http(_)) => "network problem",
            Self::Io(_) => "disk problem",
            Self::WrongChecksum(_) | Self::NoChecksum(_) => "the download failed its check",
            _ => "unexpected update data",
        }
    }
}

/// The option that moves RuneLite's home folder, for `JAVA_TOOL_OPTIONS`.
/// Java has no way to write a quote or line break there.
pub(super) fn home_option(home: &Path) -> Result<String, RuneLiteError> {
    let refuse = |why| Err(RuneLiteError::Home(why));
    let Some(text) = home.to_str() else {
        return refuse("has a name that isn't valid text");
    };
    if !home.is_absolute() {
        return refuse("isn't a full path");
    }
    if text.contains(['"', '\n', '\r']) {
        return refuse("has a quote or line break in its name");
    }
    if !platform::java_can_read(text) {
        return refuse("has letters in its name that Java can't read on this computer");
    }
    Ok(format!("-Duser.home=\"{text}\""))
}

/// Starts RuneLite's launcher in `work_dir`, where it reads and saves the
/// user's launch options. Without `id` nobody is logged in.
pub fn command(
    installed: &Installed,
    work_dir: &Path,
    home: &Path,
    id: Option<&LaunchIdentity>,
) -> Result<Command, RuneLiteError> {
    let option = home_option(home)?;
    let mut cmd = match id {
        Some(id) => base_command(&installed.java, id),
        None => clean_command(&installed.java),
    };
    // An environment variable, because RuneLite starts a second Java that
    // doesn't get this one's options.
    cmd.env("JAVA_TOOL_OPTIONS", option);
    cmd.args([options::NO_ATTACH, "-jar"]);
    cmd.arg(&installed.jar);
    cmd.current_dir(work_dir);
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::launch::tests::{env_of, id};

    fn root() -> PathBuf {
        std::env::temp_dir()
    }

    #[test]
    fn home_goes_in_the_environment_and_the_session_not_in_the_arguments() {
        let installed = Installed {
            jar: root().join("RuneLite.jar"),
            java: root().join("java"),
        };
        let home = root().join("some home");
        let cmd = command(&installed, &root(), &home, Some(&id())).unwrap();
        assert_eq!(cmd.get_program(), installed.java);
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args[..2], ["-XX:+DisableAttachMechanism", "-jar"]);
        assert_eq!(args[2..], [installed.jar.as_os_str()]);
        assert_eq!(cmd.get_current_dir(), Some(root().as_path()));
        assert_eq!(
            env_of(&cmd, "JAVA_TOOL_OPTIONS"),
            Some(Some(format!("-Duser.home=\"{}\"", home.display()).into()))
        );
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
        let cmd = command(&installed, &root(), &home, None).unwrap();
        assert!(!format!("{cmd:?}").contains("sess-123"));
        assert_eq!(env_of(&cmd, "JX_CHARACTER_ID"), None);
    }

    #[test]
    fn homes_that_could_add_java_options_are_refused() {
        for bad in ["a\"b", "a\nb", "a\rb"] {
            let e = home_option(&root().join(bad)).unwrap_err();
            assert!(e.to_string().contains("quote or line break"), "{e}");
        }
        for bad in ["", "relative/home"] {
            assert!(home_option(Path::new(bad)).is_err(), "{bad}");
        }
        for good in ["it's", "a b", "a=b;c", "a -Dx=y"] {
            assert!(home_option(&root().join(good)).is_ok(), "{good}");
        }
    }
}
