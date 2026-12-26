//! Updating by putting the app from the new .dmg in place of this one.
//! macOS keeps a program that is open going without its files.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::files;
use crate::update::{Update, UpdateError, Way};

/// `exe` is this program.
pub fn way(exe: &Path) -> Option<Box<dyn Way>> {
    let app = app_of(exe)?;
    can_replace(app).then(|| Box::new(Dmg(app.into())) as Box<dyn Way>)
}

fn app_of(exe: &Path) -> Option<&Path> {
    exe.ancestors()
        .find(|dir| dir.extension().is_some_and(|e| e == "app"))
}

/// macOS runs a download from a temporary place until it is moved, and nothing
/// can be put next to one in the .dmg.
fn can_replace(app: &Path) -> bool {
    let away = app.starts_with("/Volumes/")
        || app
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation");
    !away && app.parent().is_some_and(|dir| is_writable(dir))
}

fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".lodestone-{}", std::process::id()));
    std::fs::create_dir(&probe).is_ok() && std::fs::remove_dir(&probe).is_ok()
}

struct Dmg(PathBuf);

impl Way for Dmg {
    fn file(&self) -> &'static str {
        "macos-arm64.dmg"
    }

    fn install(&self, update: &Update) -> Result<(), UpdateError> {
        let disk = Disk::open(&update.file)?;
        replace_app(&disk.0.join("Lodestone.app"), &self.0)
    }
}

/// The .dmg as a folder, until this is dropped.
struct Disk(PathBuf);

impl Disk {
    fn open(dmg: &Path) -> Result<Self, UpdateError> {
        let at = dmg.with_extension("disk");
        std::fs::create_dir_all(&at)?;
        let mut attach = Command::new("/usr/bin/hdiutil");
        attach.args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"]);
        run(attach.arg(&at).arg(dmg), "the download couldn’t be opened")?;
        Ok(Self(at))
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let mut detach = Command::new("/usr/bin/hdiutil");
        let _ = run(detach.args(["detach", "-quiet", "-force"]).arg(&self.0), "");
    }
}

/// The old one stays until the new one is complete next to it.
fn replace_app(new: &Path, app: &Path) -> Result<(), UpdateError> {
    let beside = |name: &str| app.with_file_name(format!(".Lodestone-{name}.app"));
    let (ready, old) = (beside("new"), beside("old"));
    let result = (|| {
        files::remove(&ready)?;
        files::remove(&old)?;
        let copied = "the new version couldn’t be copied — check your free disk space";
        run(Command::new("/usr/bin/ditto").arg(new).arg(&ready), copied)?;
        let mut check = Command::new("/usr/bin/codesign");
        check.args(["--verify", "--strict"]).arg(&ready);
        run(&mut check, "the new version is damaged")?;
        std::fs::rename(app, &old).map_err(not_allowed)?;
        if let Err(e) = std::fs::rename(&ready, app) {
            std::fs::rename(&old, app)?;
            return Err(not_allowed(e));
        }
        Ok(())
    })();
    let _ = files::remove(&ready);
    if app.exists() {
        let _ = files::remove(&old);
    }
    result
}

fn not_allowed(e: std::io::Error) -> UpdateError {
    crate::log::note("replacing the app", &e);
    let text = "macOS didn’t allow it — allow Lodestone in System Settings, Privacy & Security, App Management";
    UpdateError::Install(text.into())
}

fn run(command: &mut Command, failure: &str) -> Result<(), UpdateError> {
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(UpdateError::Install(failure.into()))
    }
}

/// The last thing that Lodestone does. A new one, because macOS may still
/// count the one that is closing. `exe` is this program.
pub fn reopen(exe: &Path, _: &Update) -> std::io::Result<()> {
    let app = app_of(exe).unwrap_or(exe);
    let mut open = Command::new("/usr/bin/open");
    open.arg("-n").arg(app).spawn().map(drop)
}

/// Only Windows needs a second program for this.
pub fn finish(_: &[std::ffi::OsString]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::update::Version;

    /// An app that says `text`, signed like ours.
    fn app(at: &Path, text: &str) {
        let program = at.join("Contents/MacOS");
        std::fs::create_dir_all(&program).unwrap();
        let info = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleExecutable</key><string>lodestone</string>
<key>CFBundleIdentifier</key><string>local.lodestone.test</string></dict></plist>"#;
        std::fs::write(at.join("Contents/Info.plist"), info).unwrap();
        std::fs::create_dir_all(at.join("Contents/Resources")).unwrap();
        std::fs::write(at.join("Contents/Resources/text"), text).unwrap();
        std::fs::copy("/bin/echo", program.join("lodestone")).unwrap();
        let mut sign = Command::new("/usr/bin/codesign");
        run(sign.args(["--force", "--sign", "-"]).arg(at), "signing").unwrap();
    }

    fn says(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/text")).unwrap()
    }

    #[test]
    fn the_app_in_the_dmg_takes_the_place_of_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let (source, programs) = (dir.path().join("source"), dir.path().join("Applications"));
        app(&source.join("Lodestone.app"), "new");
        let installed = programs.join("Lodestone.app");
        app(&installed, "old");
        let file = dir.path().join("new.dmg");
        // It sometimes says that the disk is busy.
        let made = (0..3).any(|_| {
            let mut make = Command::new("/usr/bin/hdiutil");
            make.args(["create", "-quiet", "-ov", "-fs", "HFS+", "-srcfolder"]);
            run(make.arg(&source).arg(&file), "making").is_ok()
        });
        assert!(made);
        let update = Update {
            version: Version::this(),
            file,
            sha256: String::new(),
        };
        let exe = installed.join("Contents/MacOS/lodestone");
        way(&exe).unwrap().install(&update).unwrap();
        assert_eq!(says(&installed), "new");
        assert_eq!(std::fs::read_dir(&programs).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_new_app_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (new, installed) = (dir.path().join("new.app"), dir.path().join("Lodestone.app"));
        app(&new, "new");
        app(&installed, "old");
        std::fs::write(new.join("Contents/Resources/text"), "changed").unwrap();
        assert!(replace_app(&new, &installed).is_err());
        assert_eq!(says(&installed), "old");
        assert!(replace_app(&dir.path().join("gone.app"), &installed).is_err());
        assert_eq!(says(&installed), "old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn an_app_that_is_not_in_its_place_cannot_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let exe = |app: &str| PathBuf::from(format!("{app}/Contents/MacOS/lodestone"));
        assert!(way(&exe(dir.path().join("Lodestone.app").to_str().unwrap())).is_some());
        for app in [
            "/Volumes/Lodestone/Lodestone.app",
            "/private/var/folders/x/AppTranslocation/y/d/Lodestone.app",
            "/gone/Lodestone.app",
            "/src/target/debug",
        ] {
            assert!(way(&exe(app)).is_none(), "{app}");
        }
    }
}
