//! HDOS is a Java program without an app. The Dock shows such a program with
//! Java's icon once it has restarted. So Lodestone makes an app around a Java,
//! with the icon that HDOS itself downloaded.
//!
//! HDOS starts its game with `bin/java` of the Java it runs on. In the app that
//! is a small script that goes on as the program in `Contents/MacOS`: macOS
//! only counts a program there as the app.

use std::fs;
use std::io::Result;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::copies::put_in_place;
use super::disk::run;
use crate::clients::download::sha256_hex;
use crate::clients::runelite::archive::{Files, hash_folder};
use crate::files::{remove, replace};

pub const APP: &str = "HDOS.app";
/// What starts HDOS, in the app.
pub const PROGRAM: &str = "Contents/Home/bin/java";
/// What then runs. The Dock shows its name.
const JAVA: &str = "Contents/MacOS/HDOS";
const JAVA_HOME: &str = "Contents/Home";
const RECORD: &str = "app.json";

/// The option gives the running program its icon. Without it, the Dock shows
/// that of a loose program until it restarts. HDOS's launcher has that option
/// too, after ours and for a file that isn't there, so that one is left out.
const SCRIPT: &str = r#"#!/bin/sh
contents="${0%/Home/bin/java}"
icon="$contents/Resources/HDOS.icns"
for arg do
    shift
    case "$arg" in
        -Xdock:icon=*) ;;
        *) set -- "$@" "$arg" ;;
    esac
done
[ -f "$icon" ] && set -- "-Xdock:icon=$icon" "$@"
exec "$contents/MacOS/HDOS" "$@"
"#;

const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>HDOS</string>
	<key>CFBundleIconFile</key>
	<string>HDOS.icns</string>
	<key>CFBundleIdentifier</key>
	<string>local.lodestone.hdos</string>
	<key>CFBundleName</key>
	<string>HDOS</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>NSHighResolutionCapable</key>
	<true/>
</dict>
</plist>
"#;

#[derive(Serialize, Deserialize)]
struct Record {
    /// Another Java or icon gives another app.
    made_of: String,
    files: Files,
}

/// The app for the characters' copies, and what is in it.
pub struct Original {
    pub app: PathBuf,
    pub files: Files,
}

/// Made in `dir` where needed. `java` is the folder of a Java that was just
/// checked; every download has a name of its own. `home` has HDOS's files: at
/// the very first start there is no icon yet.
pub fn original(dir: &Path, java: &Path, home: &Path) -> Result<Original> {
    let app = dir.join("app").join(APP);
    let icon = icon(&home.join("hdos/bin"));
    let mut all = java
        .file_name()
        .unwrap_or_default()
        .as_encoded_bytes()
        .to_vec();
    for part in [INFO.as_bytes(), SCRIPT.as_bytes(), &icon] {
        all.extend(part);
    }
    let made_of = sha256_hex(&all);
    let record = dir.join(RECORD);
    let known = fs::read(&record).ok();
    let known: Option<Record> = known.and_then(|text| serde_json::from_slice(&text).ok());
    if let Some(known) = known.filter(|known| known.made_of == made_of)
        && hash_folder(&app).is_ok_and(|files| files == known.files)
    {
        let files = known.files;
        return Ok(Original { app, files });
    }
    let new = dir.join("app").join(format!(".new-{APP}"));
    remove(&new)?;
    let made = make(&new, java, &icon).and_then(|()| put_in_place(&new, &app));
    let _ = remove(&new);
    made?;
    let files = hash_folder(&app)?;
    let text = Record { made_of, files };
    replace(&record, &serde_json::to_vec(&text)?)?;
    let files = text.files;
    Ok(Original { app, files })
}

fn make(app: &Path, java: &Path, icon: &[u8]) -> Result<()> {
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::write(contents.join("Info.plist"), INFO)?;
    if !icon.is_empty() {
        fs::write(contents.join("Resources/HDOS.icns"), icon)?;
    }
    let home = app.join(JAVA_HOME);
    // Clones where the disk can do that, which take no space.
    let copy =
        |from: PathBuf, to: &Path| run(Command::new("/bin/cp").arg("-Rcp").arg(from).arg(to));
    copy(java.join(JAVA_HOME), &home)?;
    // Java's program finds this one next to it, and with it Java's home.
    copy(
        home.join("lib/libjli.dylib"),
        &contents.join("MacOS/libjli.dylib"),
    )?;
    let script = app.join(PROGRAM);
    fs::rename(&script, app.join(JAVA))?;
    fs::write(&script, SCRIPT)?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    // Java's own signature is for its own folder. macOS doesn't start it as
    // another app, and only takes a signed one for an app.
    let mut sign = Command::new("/usr/bin/codesign");
    run(sign.args(["--force", "--sign", "-"]).arg(app))
}

/// Apple's icon file with HDOS's pictures in it, or nothing.
fn icon(folder: &Path) -> Vec<u8> {
    const MAX: usize = 1024 * 1024;
    let mut all = vec![];
    for (kind, size) in [
        (b"ic11", 32u32),
        (b"ic12", 64),
        (b"ic07", 128),
        (b"ic08", 256),
    ] {
        let Ok(png) = fs::read(folder.join(format!("icon{size}.png"))) else {
            continue;
        };
        let is_size = |at| png.get(at..at + 4) == Some(&size.to_be_bytes());
        let is_right = png.starts_with(b"\x89PNG\r\n\x1a\n") && is_size(16) && is_size(20);
        if is_right && png.len() <= MAX {
            all.extend(kind);
            all.extend((png.len() as u32 + 8).to_be_bytes());
            all.extend(png);
        }
    }
    if all.is_empty() {
        return all;
    }
    let mut file = b"icns".to_vec();
    file.extend((all.len() as u32 + 8).to_be_bytes());
    file.extend(all);
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::launch::LaunchError;
    use crate::platform::macos::copies::{is_in_use, tests::signature};
    use crate::platform::macos::launch::hdos_copy;

    struct Setup {
        dir: tempfile::TempDir,
    }

    impl Setup {
        /// With a Java whose program is a shell.
        fn new() -> Self {
            let this = Self {
                dir: tempfile::tempdir().unwrap(),
            };
            this.java("java-1");
            fs::create_dir_all(this.path("home/hdos/bin")).unwrap();
            this
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn java(&self, name: &str) {
            let home = self.path(name).join(JAVA_HOME);
            fs::create_dir_all(home.join("bin")).unwrap();
            fs::create_dir_all(home.join("lib")).unwrap();
            for name in ["lib/libjli.dylib", "bin/java"] {
                let file = home.join(name);
                fs::write(&file, fs::read("/bin/bash").unwrap()).unwrap();
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }

        fn picture(&self, size: u32, says: u32) {
            let mut png = b"\x89PNG\r\n\x1a\n....IHDR".to_vec();
            png.extend(says.to_be_bytes());
            png.extend(says.to_be_bytes());
            let file = self.path(&format!("home/hdos/bin/icon{size}.png"));
            fs::write(file, png).unwrap();
        }

        fn original(&self, java: &str) -> Original {
            original(&self.path("a folder"), &self.path(java), &self.path("home")).unwrap()
        }
    }

    #[test]
    fn the_game_of_hdos_runs_as_the_app() {
        let s = Setup::new();
        let made = s.original("java-1");
        let home = made.app.join(JAVA_HOME);
        // As HDOS starts it.
        let said = Command::new(home.join("bin/java"))
            .args([
                "-c",
                "/bin/ps -o comm= -p $$; echo \"$1\"",
                "x",
                "two words",
            ])
            .output()
            .unwrap();
        let said = String::from_utf8(said.stdout).unwrap();
        let expected = format!("{}\ntwo words\n", made.app.join(JAVA).display());
        assert_eq!(said, expected);
        // Without this macOS doesn't take it for an app, and the Dock forgets
        // the icon.
        signature(&made.app).unwrap();
        assert!(made.app.join("Contents/_CodeSignature").is_dir());
    }

    #[test]
    fn it_shows_its_own_icon_and_name() {
        let s = Setup::new();
        // One that says what it gets.
        let echo = fs::read("/bin/echo").unwrap();
        fs::write(s.path("java-1").join(JAVA_HOME).join("bin/java"), echo).unwrap();
        let said = || {
            let made = s.original("java-1");
            // HDOS's launcher names an icon that isn't there.
            let theirs = ["-cp", "a b", "-Xdock:icon=/a b/../desktop.icns", "Main", ""];
            let said = Command::new(made.app.join(PROGRAM)).args(theirs).output();
            let icon = made.app.join("Contents/Resources/HDOS.icns");
            (String::from_utf8(said.unwrap().stdout).unwrap(), icon)
        };
        assert_eq!(said().0, "-cp a b Main \n");
        // The Dock shows this one until it restarts.
        assert!(JAVA.ends_with("/HDOS") && INFO.contains("<string>HDOS</string>"));
        s.picture(128, 128);
        let (text, icon) = said();
        assert_eq!(
            text,
            format!("-Xdock:icon={} -cp a b Main \n", icon.display())
        );
    }

    #[test]
    fn it_is_made_again_only_for_another_java_or_icon_or_when_damaged() {
        let s = Setup::new();
        let made = s.original("java-1");
        let icon = made.app.join("Contents/Resources/HDOS.icns");
        assert!(!icon.exists());
        let mark = || {
            fs::metadata(made.app.join(PROGRAM))
                .unwrap()
                .modified()
                .unwrap()
        };
        let first = mark();
        assert!(s.original("java-1").files == made.files);
        assert_eq!(mark(), first);

        s.picture(128, 128);
        // Not what its name says.
        s.picture(64, 32);
        let with_icon = s.original("java-1");
        let text = fs::read(&icon).unwrap();
        assert_eq!(&text[..4], b"icns");
        assert_eq!(text[4..8], (text.len() as u32).to_be_bytes());
        assert_eq!(&text[8..12], b"ic07");
        assert_eq!(text.len(), 8 + 8 + 24);
        assert!(with_icon.files != made.files);

        fs::write(&icon, "damaged").unwrap();
        assert!(s.original("java-1").files == with_icon.files);
        assert_eq!(fs::read(&icon).unwrap(), text);
        s.java("java-2");
        let before = mark();
        s.original("java-2");
        assert_ne!(mark(), before);
    }

    #[test]
    fn a_character_whose_hdos_is_open_can_start_it_again_after_a_change() {
        let s = Setup::new();
        let folder = s.path("characters/1");
        let ready = |java: &str| {
            let java = s.path(java).join(crate::platform::macos::JAVA_PROGRAM);
            hdos_copy(&s.path("a folder"), &java, &s.path("home"), &folder)
        };
        let has_icon = |copy: &Path| copy.join("Contents/Resources/HDOS.icns").exists();
        let copy = ready("java-1").unwrap();
        let mut open = Command::new(copy.join(PROGRAM))
            .args(["-c", "/bin/sleep 60; :"])
            .spawn()
            .unwrap();
        // HDOS downloads its icons while it is open the first time.
        s.picture(128, 128);
        while !is_in_use(&copy) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let again = ready("java-1").map(|copy| has_icon(&copy));
        let text = copy.join("Contents/Info.plist");
        fs::write(&text, "changed").unwrap();
        let changed = ready("java-1");
        open.kill().unwrap();
        open.wait().unwrap();
        assert!(!again.unwrap(), "the one that is open");
        assert!(matches!(changed, Err(LaunchError::CopyInUse(APP))));
        assert!(has_icon(&ready("java-1").unwrap()));
        assert_eq!(fs::read_to_string(text).unwrap(), INFO);
    }
}
