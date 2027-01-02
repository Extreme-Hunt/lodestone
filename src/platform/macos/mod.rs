//! macOS: login keychain, code signatures, and an app for every character's game.

mod consts;
mod copies;
mod disk;
mod dock;
mod front;
mod hdos_app;
mod keychain;
mod launch;
pub mod login;
mod rs3_game;
mod runelite;
mod shortcut;
pub mod update;
mod verify;

use std::path::{Path, PathBuf};

use super::unix::open_with;
pub use copies::{has_rs3_open, is_steam_open};
pub use front::{close_windows, programs, show};
pub use rs3_game::run_helper;
pub use shortcut::make as make_shortcut;

pub use super::unix::{
    Family, HAS_TRAY, create_file, create_private_dir, create_private_file, detach, is_crash,
    is_locked, local_day, summon,
};
use crate::auth::consts::STORE_SERVICE;
use crate::clients::ahead::Stopper;
use crate::clients::download::HttpWeb;
use crate::clients::rs3::install::{FetchInstaller, Layout, Part};
use crate::clients::{Launcher, Program, Rs3Installer};
use crate::graphics::{Card, Found, Graphics};
use crate::startup::{Startup, StartupFile};
use crate::store::SecretStore;
use crate::tray::Tray;

pub const STORE_MESSAGE: &str = "Lodestone couldn't read its saved logins — allow access when macOS asks, or re-add the account";
/// The program in the folder of a Java.
pub const JAVA_PROGRAM: &str = "Contents/Home/bin/java";
/// Whether quitting can end Lodestone before its window has closed.
pub const QUITS_AT_ONCE: bool = true;
/// For when Lodestone was told to start by itself and doesn't.
pub const STARTUP_HINT: Option<&str> =
    Some("If it doesn’t start, switch it on in System Settings, General, Login Items.");
pub const LOGIN_START_MESSAGE: &str = "The sign-in window couldn't start — try again";
/// The user may choose a RuneLite.app instead of the official one.
pub const CHOOSES_RUNELITE: bool = true;
/// macOS chooses the graphics card, and no program can change that.
pub const HAS_GRAPHICS: bool = false;
/// Below the choice of a graphics card.
pub const GRAPHICS_HINT: &str = "";

pub fn graphics(cards: Vec<Card>) -> Found {
    Found {
        cards,
        ..Found::default()
    }
}

pub fn use_graphics(_: &mut std::process::Command, _: Graphics) {}

pub const RS3_ENTRY: &str = "RuneScape.app";
pub const RS3_DOWNLOAD_SIZE: &str = "~15 MB";

const RS3: Layout = Layout {
    parts: &[Part {
        name: RS3_ENTRY,
        verify: verify::verify_rs3,
    }],
    manifest_url: consts::RS3_MANIFEST_URL,
};

/// Jagex's own client, next to RuneLite.
pub const OLD_SCHOOL: Option<Program> = Some(Program {
    entry: OLD_SCHOOL_ENTRY,
    download_size: "~20 MB",
});
const OLD_SCHOOL_ENTRY: &str = "osclient.app";

const OLD_SCHOOL_LAYOUT: Layout = Layout {
    parts: &[Part {
        name: OLD_SCHOOL_ENTRY,
        verify: verify::verify_old_school,
    }],
    manifest_url: consts::OLD_SCHOOL_MANIFEST_URL,
};

#[cfg(test)]
pub const INJECTION_EXAMPLES: [&str; 3] = [
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    launch::HOME_OVERRIDE,
];

/// `name` is in upper case.
pub fn is_injection_var(name: &str) -> bool {
    name.starts_with("DYLD_") || name == launch::HOME_OVERRIDE
}

pub fn settings_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(consts::APP_SUPPORT_DIR)
}

pub fn cache_dir() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_default()
        .join("Library/Caches/Lodestone")
}

/// Under this name the desktop knows the program. Only Linux uses it.
pub fn app_id() -> String {
    "lodestone".into()
}

/// Whether newer versions come from the place where this one was installed.
pub fn is_updated_by_system() -> bool {
    false
}

/// What the games see as the user's home folder.
pub fn games_home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// Where Jagex's games keep their files.
pub fn jagex_dir() -> PathBuf {
    games_home().join("Jagex")
}

pub fn steam_folders() -> Vec<PathBuf> {
    vec![games_home().join("Library/Application Support/Steam")]
}

/// What starts Lodestone, when `exe` is this program.
/// `None` in a place where it doesn't stay.
pub fn opened_file(exe: &Path) -> Option<PathBuf> {
    app_of(exe).ok().map(|_| exe.to_owned())
}

/// What has to come after that file.
pub fn opened_with(_: &Path) -> &'static str {
    ""
}

/// In front of the clients for a shortcut, and after one was made.
pub const SHORTCUT: &str = "Put a shortcut on your desktop that starts";
pub const SHORTCUT_MADE: &str = "It’s on your desktop";

pub fn has_shortcuts() -> bool {
    true
}

pub fn tray(dir: &Path, wake: impl Fn() + Clone + Send + Sync + 'static) -> Option<Box<dyn Tray>> {
    Some(Box::new(dock::Dock::new(dir, wake)))
}

/// `exe` is this program.
pub fn startup(exe: &Path) -> Box<dyn Startup> {
    let home = std::env::home_dir().unwrap_or_default();
    Box::new(StartupFile {
        path: home.join("Library/LaunchAgents/local.lodestone.plist"),
        text: launch_agent(exe),
        or: None,
    })
}

/// Opens the app the way Finder does, which also brings an open one to the
/// front instead of starting a second.
fn launch_agent(exe: &Path) -> Result<String, &'static str> {
    let app = app_of(exe)?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>local.lodestone</string>
	<key>ProgramArguments</key>
	<array>
		<string>/usr/bin/open</string>
		<string>{app}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
</dict>
</plist>
"#
    ))
}

/// The app with this program in it, in a place where it stays.
fn app_of(exe: &Path) -> Result<&str, &'static str> {
    let app = exe
        .ancestors()
        .find(|dir| dir.extension().is_some_and(|e| e == "app"))
        .and_then(Path::to_str)
        .ok_or("this Lodestone isn’t an app")?;
    // macOS runs a download from a temporary place until it is moved.
    if app.starts_with("/Volumes/") || app.contains("/AppTranslocation/") {
        return Err("move Lodestone to Applications first");
    }
    Ok(app)
}

/// Whether the system is set to show less movement.
pub fn wants_less_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Opens a web or Steam address in the program the user has for it.
pub fn open_address(address: &str) -> std::io::Result<()> {
    open_with("/usr/bin/open", address)
}

/// The game clients are next to settings.json.
pub fn data_dir() -> PathBuf {
    settings_dir()
}

pub fn open_store() -> Box<dyn SecretStore> {
    Box::new(keychain::KeychainStore::new(STORE_SERVICE))
}

pub const CAN_SHOW: bool = true;

pub fn system_launcher(stopper: &Stopper) -> Box<dyn Launcher> {
    Box::new(launch::SystemLauncher::new(
        data_dir(),
        HttpWeb::new().stopped_by(stopper),
    ))
}

pub fn rs3_installer(stopper: &Stopper) -> Box<dyn Rs3Installer> {
    Box::new(FetchInstaller {
        fetch: HttpWeb::without_redirects().stopped_by(stopper),
        layout: RS3,
    })
}

pub fn old_school_installer(stopper: &Stopper) -> Option<Box<dyn Rs3Installer>> {
    Some(Box::new(FetchInstaller {
        fetch: HttpWeb::without_redirects().stopped_by(stopper),
        layout: OLD_SCHOOL_LAYOUT,
    }))
}

/// Java on macOS reads every name.
pub fn java_can_read(_text: &str) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::*;
    use crate::clients::download::{DownloadError, Reply, Web};

    #[test]
    fn the_launch_agent_opens_the_app_where_it_stays() {
        let exe = |app: &str| PathBuf::from(format!("{app}/Contents/MacOS/lodestone"));
        let text = launch_agent(&exe("/Applications/A & B/Lodestone.app")).unwrap();
        assert!(text.contains("<string>/Applications/A &amp; B/Lodestone.app</string>"));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.plist");
        std::fs::write(&file, text).unwrap();
        let lint = std::process::Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(&file)
            .status();
        assert!(lint.unwrap().success());
        for app in [
            "/Volumes/Lodestone/Lodestone.app",
            "/private/var/folders/x/AppTranslocation/y/d/Lodestone.app",
            "/src/target/debug",
        ] {
            assert!(launch_agent(&exe(app)).is_err(), "{app}");
        }
    }

    /// GitHub limits how often one address may ask it something, and its own
    /// computers share theirs. There `ci.yml` gives a key, for GitHub only.
    struct WithKey(HttpWeb);

    impl Web for WithKey {
        fn get(
            &self,
            url: &Url,
            limit: u64,
            received: &dyn Fn(u64),
        ) -> Result<Reply, DownloadError> {
            let key = std::env::var("GH_TOKEN").ok();
            let Some(key) = key.filter(|_| url.host_str() == Some("api.github.com")) else {
                return self.0.get(url, limit, received);
            };
            let failed = |e: ureq::Error| DownloadError::Http(e.to_string());
            let mut reply = crate::http::agent()
                .get(url.as_str())
                .header("Authorization", format!("Bearer {key}"))
                .call()
                .map_err(failed)?;
            assert_eq!(reply.status(), 200, "{url}");
            let body = reply.body_mut().with_config().limit(limit);
            Ok(Reply {
                body: body.read_to_vec().map_err(failed)?,
                ..Reply::default()
            })
        }

        fn head(&self, url: &Url) -> Result<Reply, DownloadError> {
            self.0.head(url)
        }
    }

    #[test]
    #[ignore = "downloads ~35 MB from Jagex's CDN and ~130 MB from RuneLite"]
    fn live_installs_verify() {
        use crate::clients::rs3::install::tests::live;
        use crate::clients::runelite::install;
        live(rs3_installer(&Stopper::default()).as_ref(), &[RS3_ENTRY]);
        live(
            old_school_installer(&Stopper::default()).unwrap().as_ref(),
            &[OLD_SCHOOL_ENTRY],
        );
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for is_arm in [true, false] {
                let dir = dir.path().join(is_arm.to_string());
                scope.spawn(move || {
                    let getting = runelite::Getting {
                        web: &WithKey(HttpWeb::new()),
                        dir: &dir,
                        check: verify::verify_runelite_original,
                        is_arm,
                    };
                    let original = getting.ensure(0, &|_| {}).unwrap();
                    let copy = copies::ready(&launch::RUNELITE, &original, &dir.join("1"));
                    let copy = copy.unwrap();
                    verify::verify_runelite_original(&copy).unwrap();
                    // What the very first start checks too.
                    verify::check_runelite_vmargs(&copy).unwrap();
                    // What RuneLite itself saves in an app that isn't a copy.
                    for file in [verify::CONFIG_REL, verify::SETTINGS_REL] {
                        std::fs::write(copy.join(file), "{}").unwrap();
                        verify::verify_own_runelite(&copy).unwrap();
                    }
                    assert!(verify::verify_runelite(&copy).is_err());
                    std::fs::write(copy.join("Contents/Resources/other"), "").unwrap();
                    assert!(verify::verify_own_runelite(&copy).is_err());

                    let dir = dir.join("hdos");
                    let url = launch::java_url(is_arm);
                    let java = install::ensure_java(getting.web, &dir, &url, 0, &|_| {}).unwrap();
                    let copy = launch::hdos_copy(&dir, &java, &dir, &dir.join("1")).unwrap();
                    // The other one needs Rosetta.
                    if is_arm == runelite::is_arm() {
                        let java = copy.join("Contents/Home/bin/java");
                        let mut java = std::process::Command::new(java);
                        let said = java.arg("-version").env_remove("GH_TOKEN").output();
                        assert!(said.unwrap().status.success());
                    }
                });
            }
        });
    }
}
