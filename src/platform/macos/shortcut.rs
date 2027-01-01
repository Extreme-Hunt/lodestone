//! A shortcut on the desktop: a small app that only opens Lodestone with what
//! it must start.

use std::fs;
use std::io::{Error, Result};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::copies::put_in_place;
use crate::files::remove;
use crate::shortcut::{START, Wish};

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
	<key>LSUIElement</key>
	<true/>
</dict>
</plist>
"#;

/// `exe` is this program.
pub fn make(exe: &Path, name: &str, wish: &Wish) -> Result<()> {
    let desktop = std::env::home_dir().unwrap_or_default().join("Desktop");
    make_in(
        &desktop,
        super::app_of(exe).map_err(Error::other)?,
        name,
        wish,
    )
}

fn make_in(desktop: &Path, lodestone: &str, name: &str, wish: &Wish) -> Result<()> {
    let app = desktop.join(format!("{name}.app"));
    if app.exists() && !is_ours(&app) {
        return Err(Error::other(format!("there is another “{name}” already")));
    }
    let new = desktop.join(format!(".{name}.new"));
    remove(&new)?;
    let made = fill(&new, lodestone, wish).and_then(|()| put_in_place(&new, &app));
    let _ = remove(&new);
    made
}

fn is_ours(app: &Path) -> bool {
    fs::read(app.join("Contents/Info.plist")).is_ok_and(|info| info == INFO.as_bytes())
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
    let words = wish.words();
    format!("#!/bin/sh\nexec /usr/bin/open -n -a '{quoted}' --args {START} {words}\n")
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
        let make = |id| {
            make_in(
                dir.path(),
                "/It's here/Lodestone.app",
                "A (RuneLite)",
                &wish(id),
            )
        };
        let app = dir.path().join("A (RuneLite).app");
        let start = app.join("Contents/MacOS/start");
        make("1").unwrap();
        // Again, such as after Lodestone was moved.
        make("2").unwrap();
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
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "nothing stays behind"
        );
    }

    #[test]
    fn what_isnt_ours_stays() {
        let dir = tempfile::tempdir().unwrap();
        let theirs = dir.path().join("A.app");
        fs::create_dir(&theirs).unwrap();
        let wish = Wish::new(Client::RuneLite, "1").unwrap();
        assert!(make_in(dir.path(), "/Lodestone.app", "A", &wish).is_err());
        assert!(theirs.is_dir());
    }
}
