//! A shortcut on the desktop: a small app that only opens Lodestone with what
//! it must start.

use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::copies::put_in_place;
use crate::files::remove;
use crate::shortcut::{START, Wish, place};

/// A script names no processor. Without the list, macOS can take it for an
/// Intel app, and ask for Rosetta or not open it at all.
const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>start</string>
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>
	<key>CFBundleIdentifier</key>
	<string>local.lodestone.shortcut</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>LSArchitecturePriority</key>
	<array>
		<string>arm64</string>
		<string>x86_64</string>
	</array>
	<key>LSUIElement</key>
	<true/>
</dict>
</plist>
"#;

const IDENTIFIER: &str = "<string>local.lodestone.shortcut</string>";

/// `exe` is this program. Returns what it is called. Waits while macOS asks the
/// user whether Lodestone may do this.
pub fn make(exe: &Path, name: &str, wish: &Wish) -> Result<String> {
    let desktop = std::env::home_dir().unwrap_or_default().join("Desktop");
    let app = super::app_of(exe).map_err(Error::other)?;
    make_in(&desktop, app, name, wish).map_err(|e| match e.kind() {
        ErrorKind::PermissionDenied => Error::other(
            "macOS doesn’t let Lodestone use your desktop. You can allow it in System Settings, under Privacy & Security, Files & Folders",
        ),
        _ => e,
    })
}

fn make_in(desktop: &Path, lodestone: &str, name: &str, wish: &Wish) -> Result<String> {
    // Without permission every name would look free.
    fs::read_dir(desktop)?;
    let (app, name) = place(desktop, name, "app", |app| is_same(app, wish))?;
    let new = desktop.join(format!(".{name}.new"));
    remove(&new)?;
    let made = fill(&new, lodestone, wish).and_then(|()| put_in_place(&new, &app));
    let _ = remove(&new);
    made.map(|()| name)
}

/// Whether it is one of ours, for the same game and character. Another
/// Lodestone may have made it.
fn is_same(app: &Path, wish: &Wish) -> bool {
    let has = |file: &str, text: &str| {
        let file = fs::read_to_string(app.join("Contents").join(file));
        file.is_ok_and(|all| all.contains(text))
    };
    has("Info.plist", IDENTIFIER) && has("MacOS/start", &arguments(wish))
}

fn arguments(wish: &Wish) -> String {
    format!(" {START} {}\n", wish.words())
}

fn fill(app: &Path, lodestone: &str, wish: &Wish) -> Result<()> {
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::write(contents.join("Info.plist"), INFO)?;
    let icon = PathBuf::from(lodestone).join("Contents/Resources/AppIcon.icns");
    if icon.is_file() {
        fs::copy(icon, contents.join("Resources/AppIcon.icns"))?;
    }
    let start = contents.join("MacOS/start");
    fs::write(&start, script(lodestone, wish))?;
    fs::set_permissions(&start, fs::Permissions::from_mode(0o755))
}

/// A new Lodestone passes it on when one is open already, and ends.
fn script(lodestone: &str, wish: &Wish) -> String {
    let quoted = lodestone.replace('\'', r"'\''");
    let arguments = arguments(wish);
    format!("#!/bin/sh\nexec /usr/bin/open -n -a '{quoted}' --args{arguments}")
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::clients::Client;

    #[test]
    fn a_shortcut_is_an_app_that_opens_lodestone() {
        let dir = tempfile::tempdir().unwrap();
        let wish = |id| Wish::new(Client::RuneLite, id).unwrap();
        let make = |lodestone, id| make_in(dir.path(), lodestone, "A (RuneLite)", &wish(id));
        let app = dir.path().join("A (RuneLite).app");
        let start = app.join("Contents/MacOS/start");
        make("/Lodestone.app", "2").unwrap();
        // Again, after Lodestone was moved.
        let name = make("/It's here/Lodestone.app", "2").unwrap();
        assert_eq!(name, "A (RuneLite)");
        let words = fs::read_to_string(&start).unwrap();
        let words = words.replace("exec /usr/bin/open", "printf '%s\\n'");
        let said = Command::new("/bin/sh").args(["-c", &words]).output();
        let said = String::from_utf8(said.unwrap().stdout).unwrap();
        let all: Vec<_> = said.lines().collect();
        let wanted = [
            "-n",
            "-a",
            "/It's here/Lodestone.app",
            "--args",
            "--start",
            "runelite",
            "2",
        ];
        assert_eq!(all, wanted);
        let mut check = Command::new("/usr/bin/plutil");
        let check = check.arg("-lint").arg(app.join("Contents/Info.plist"));
        assert!(check.output().unwrap().status.success());
        let mut first = Command::new("/usr/bin/plutil");
        first.args(["-extract", "LSArchitecturePriority.0", "raw"]);
        let first = first.arg(app.join("Contents/Info.plist")).output();
        assert_eq!(first.unwrap().stdout, b"arm64\n");
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "nothing stays behind"
        );
        // Another character with the same name.
        assert_eq!(make("/Lodestone.app", "22").unwrap(), "A (RuneLite) 2");
        assert!(fs::read_to_string(&start).unwrap().ends_with(" 2\n"));
    }

    #[test]
    fn what_isnt_ours_stays() {
        let dir = tempfile::tempdir().unwrap();
        let theirs = dir.path().join("A.app");
        fs::create_dir(&theirs).unwrap();
        let wish = Wish::new(Client::RuneLite, "1").unwrap();
        let name = make_in(dir.path(), "/Lodestone.app", "A", &wish).unwrap();
        assert_eq!(name, "A 2");
        assert_eq!(fs::read_dir(&theirs).unwrap().count(), 0);
        assert!(INFO.contains(IDENTIFIER));
        // With the same script, but not one of ours.
        fill(&theirs, "/Lodestone.app", &wish).unwrap();
        assert!(is_same(&theirs, &wish));
        fs::write(theirs.join("Contents/Info.plist"), "another").unwrap();
        assert!(!is_same(&theirs, &wish));
        // A desktop that can't be read isn't an empty one.
        assert!(make_in(&dir.path().join("gone"), "/Lodestone.app", "A", &wish).is_err());
        assert!(!dir.path().join("gone").exists());
    }
}
