//! Updating by putting the app from the new .dmg in place of this one.
//! macOS keeps a program that is open going without its files.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use rustix::fs::{CWD, RenameFlags, renameat_with};

use super::disk::{self, Disk};
use crate::files;
use crate::update::{Update, UpdateError, Way};

/// `exe` is this program.
pub fn way(exe: &Path) -> Option<Box<dyn Way>> {
    let app = app_of(exe)?;
    remove_unfinished(app);
    can_replace(app).then(|| Box::new(Dmg(app.into())) as Box<dyn Way>)
}

/// Removes the downloads of earlier updates.
pub fn clear(dir: &Path) -> std::io::Result<()> {
    disk::close_left(dir);
    files::remove(dir)
}

/// What an update left that was cut off: a hidden app next to this one.
fn remove_unfinished(app: &Path) {
    let beside = app.parent().and_then(|dir| std::fs::read_dir(dir).ok());
    for entry in beside.into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let number = name
            .strip_prefix(".Lodestone-")
            .and_then(|n| n.strip_suffix(".app"));
        let is_ours = number.is_some_and(|n| n.parse::<u32>().is_ok());
        // Another user of this Mac may be updating right now.
        let changed = entry.metadata().and_then(|m| m.modified());
        let is_old = changed.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LEFT_BEHIND));
        if is_ours && is_old {
            let _ = files::remove(&entry.path());
        }
    }
}

const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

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
    !away && app.parent().is_some_and(is_writable)
}

fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".lodestone-{}", std::process::id()));
    std::fs::create_dir(&probe).is_ok() && std::fs::remove_dir(&probe).is_ok()
}

struct Dmg(PathBuf);

impl Way for Dmg {
    fn file(&self) -> &'static str {
        "macos-universal.dmg"
    }

    fn install(&self, update: &Update) -> Result<(), UpdateError> {
        let disk = Disk::open(&update.file).map_err(|e| {
            crate::log::note("opening the update", &e);
            UpdateError::Install("the download couldn’t be opened".into())
        })?;
        replace_app(&disk.path().join("Lodestone.app"), &self.0)
    }
}

/// The new one is made complete next to the old one, and then they change
/// places in one step: there always is an app.
fn replace_app(new: &Path, app: &Path) -> Result<(), UpdateError> {
    let ready = app.with_file_name(format!(".Lodestone-{}.app", std::process::id()));
    let result = (|| {
        files::remove(&ready)?;
        let copied = "the new version couldn’t be copied — check your free disk space";
        run(Command::new("/usr/bin/ditto").arg(new).arg(&ready), copied)?;
        let mut check = Command::new("/usr/bin/codesign");
        check.args(["--verify", "--strict"]).arg(&ready);
        run(&mut check, "the new version is damaged")?;
        renameat_with(CWD, &ready, CWD, app, RenameFlags::EXCHANGE)
            .map_err(|e| not_allowed(e.into()))
    })();
    // The old one, or a new one that isn't right.
    let _ = files::remove(&ready);
    result
}

fn not_allowed(e: std::io::Error) -> UpdateError {
    crate::log::note("replacing the app", &e);
    let text = "macOS didn’t allow it — allow Lodestone in System Settings, Privacy & Security, App Management";
    UpdateError::Install(text.into())
}

fn run(command: &mut Command, failure: &str) -> Result<(), UpdateError> {
    disk::run(command).map_err(|e| {
        crate::log::note("preparing the update", &e);
        UpdateError::Install(failure.into())
    })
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
pub(super) mod tests {
    use super::*;
    use crate::feeds::update::Version;

    /// An app that says `text`, signed like ours.
    pub fn app(at: &Path, text: &str) {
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

    /// A .dmg with what is in `source`.
    pub fn dmg(source: &Path, file: &Path) {
        // It sometimes says that the disk is busy.
        let made = (0..3).any(|_| {
            let mut make = Command::new("/usr/bin/hdiutil");
            make.args(["create", "-quiet", "-ov", "-fs", "HFS+", "-srcfolder"]);
            run(make.arg(source).arg(file), "making").is_ok()
        });
        assert!(made);
    }

    fn says(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/text")).unwrap()
    }

    #[test]
    fn what_a_cut_off_update_left_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        let all = [
            ".Lodestone-12.app",
            ".Lodestone-13.app",
            ".Lodestone-x.app",
            "Lodestone.app",
        ];
        for name in all {
            std::fs::create_dir(path(name)).unwrap();
            if name != ".Lodestone-13.app" {
                let old = std::time::SystemTime::now() - 2 * LEFT_BEHIND;
                let folder = std::fs::File::open(path(name)).unwrap();
                folder.set_modified(old).unwrap();
            }
        }
        way(&path("Lodestone.app/Contents/MacOS/lodestone")).unwrap();
        let left = all.map(|name| path(name).exists());
        assert_eq!(left, [false, true, true, true]);
    }

    #[test]
    fn the_app_in_the_dmg_takes_the_place_of_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let (source, programs) = (dir.path().join("source"), dir.path().join("Applications"));
        app(&source.join("Lodestone.app"), "new");
        let installed = programs.join("Lodestone.app");
        app(&installed, "old");
        let file = dir.path().join("new.dmg");
        dmg(&source, &file);
        let update = Update {
            version: Version::this(),
            file,
            sha256: String::new(),
            list: PathBuf::new(),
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
