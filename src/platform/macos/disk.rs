//! A .dmg as a folder.

use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// An opened .dmg, until this is dropped.
pub struct Disk(PathBuf);

impl Disk {
    pub fn open(dmg: &Path) -> Result<Self> {
        let at = dmg.with_extension("disk");
        std::fs::create_dir_all(&at)?;
        let mut attach = Command::new("/usr/bin/hdiutil");
        attach.args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"]);
        run(attach.arg(&at).arg(dmg))?;
        Ok(Self(at))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let mut detach = Command::new("/usr/bin/hdiutil");
        let _ = run(detach.args(["detach", "-quiet", "-force"]).arg(&self.0));
    }
}

/// Runs one of the system's own programs to its end, without its output.
pub fn run(command: &mut Command) -> Result<()> {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        let program = command.get_program().to_string_lossy();
        Err(Error::other(format!("{program}: {status}")))
    }
}
