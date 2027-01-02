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
        // From a time when Lodestone ended halfway. The new one would go on
        // top of it.
        if is_opened(&at) {
            close(&at);
        }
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
        close(&self.0);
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

/// Whether another disk than that of its folder is at `path`.
fn is_opened(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |path: &Path| std::fs::symlink_metadata(path).map(|m| m.dev()).ok();
    let (here, around) = (device(path), path.parent().and_then(device));
    here.is_some() && around.is_some() && here != around
}

fn close(at: &Path) {
    let mut detach = Command::new("/usr/bin/hdiutil");
    let _ = run(detach.args(["detach", "-quiet", "-force"]).arg(at));
}

/// Those that stayed open in the folders in `dir` because Lodestone ended
/// halfway. Nothing in them can be removed.
pub fn close_left(dir: &Path) {
    let inside = |dir: &Path| {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect::<Vec<_>>()
    };
    for path in inside(dir).iter().flat_map(|folder| inside(folder)) {
        if is_opened(&path) {
            close(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::macos::update::tests::dmg;

    #[test]
    fn a_disk_that_was_left_open_is_closed_first() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        std::fs::create_dir(&source).unwrap();
        let folder = dir.path().join("update/1-0");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("new.dmg");
        let says = |disk: &Disk| std::fs::read_to_string(disk.path().join("text")).unwrap();
        std::fs::write(source.join("text"), "old").unwrap();
        dmg(&source, &file);
        // As when Lodestone ends before it can close it.
        let left = std::mem::ManuallyDrop::new(Disk::open(&file).unwrap());
        assert_eq!(says(&left), "old");

        std::fs::write(source.join("text"), "new").unwrap();
        dmg(&source, &file);
        let disk = Disk::open(&file).unwrap();
        assert_eq!(says(&disk), "new");
        drop(disk);
        assert!(!is_opened(left.path()), "one is still open below it");

        let _left = std::mem::ManuallyDrop::new(Disk::open(&file).unwrap());
        let update = dir.path().join("update");
        crate::platform::macos::update::clear(&update).unwrap();
        assert!(!update.exists());
    }
}
