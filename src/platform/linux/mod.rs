//! Linux: logins in the desktop's password store, Jagex's own OpenPGP
//! signature, and Lodestone's own copy of RuneLite.

mod appdir;
mod appimage;
mod flatpak;
mod graphics;
pub mod login;
mod motion;
mod portal;
mod rs3;
mod shortcut;
mod store;
pub mod update;

use std::ffi::OsString;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use super::inbox::Inbox;
use super::unix::open_with;
pub use super::unix::{
    Family, HAS_TRAY, create_file, create_private_dir, create_private_file, detach, is_crash,
    is_locked, local_day, summon,
};
use crate::clients::ahead::Stopper;
use crate::clients::download::HttpWeb;
use crate::clients::launch::LaunchError;
use crate::clients::managed::ManagedLauncher;
use crate::clients::{Launcher, Program, Rs3Installer};
use crate::startup::{Startup, StartupFile};
use crate::store::SecretStore;
use crate::tray::{Asked, Offer, Tray};
use crate::update::IS_PACKAGED;
pub use graphics::{graphics, use_graphics};
pub use motion::wants_less_motion;
pub use shortcut::make as make_shortcut;

pub const STORE_MESSAGE: &str = "Your password store couldn't read or save this login — unlock it (GNOME Keyring or KDE Wallet) and try again";
/// The program in the folder of a Java.
pub const JAVA_PROGRAM: &str = "bin/java";
/// Whether quitting can end Lodestone before its window has closed.
pub const QUITS_AT_ONCE: bool = false;
/// For when Lodestone was told to start by itself and doesn't.
pub const STARTUP_HINT: Option<&str> = None;
pub const LOGIN_START_MESSAGE: &str = "The sign-in window couldn't start — try again";
pub const CHOOSES_RUNELITE: bool = false;
pub const HAS_GRAPHICS: bool = true;
/// Below the choice of a graphics card.
pub const GRAPHICS_HINT: &str = "For games that you start from now on.";
pub const RS3_ENTRY: &str = "RuneScape.AppImage";
pub const RS3_DOWNLOAD_SIZE: &str = "~8 MB";
/// Jagex has no client for it on Linux.
pub const OLD_SCHOOL: Option<Program> = None;

#[cfg(test)]
pub const INJECTION_EXAMPLES: [&str; 4] = ["LD_PRELOAD", "LD_AUDIT", "TARGET_APPIMAGE", "APPIMAGE"];

/// `name` is in upper case. The first two load code into any program, the
/// third makes an AppImage run another file than itself.
pub fn is_injection_var(name: &str) -> bool {
    matches!(name, "LD_PRELOAD" | "LD_AUDIT" | "TARGET_APPIMAGE") || appdir::VARS.contains(&name)
}

pub fn cache_dir() -> PathBuf {
    xdg_dir(std::env::var_os("XDG_CACHE_HOME"), ".cache")
}

/// Under this name the desktop knows the menu entry, and with it the icon.
pub fn app_id() -> String {
    flatpak::id().unwrap_or_else(|| "lodestone".into())
}

/// Whether newer versions come from the place where this one was installed. Not
/// for our own `.flatpak`: that is one file, which nothing looks for updates of.
pub fn is_updated_by_system() -> bool {
    flatpak::id().is_some() && !IS_PACKAGED
}

/// What the games see as the user's home folder.
pub fn games_home() -> PathBuf {
    match flatpak::id() {
        Some(_) => flatpak::games_home(),
        None => std::env::home_dir().unwrap_or_default(),
    }
}

/// Where Jagex's games keep their files.
pub fn jagex_dir() -> PathBuf {
    games_home().join("Jagex")
}

/// Without an icon or a menu: only shortcuts come in here.
struct Shortcuts {
    asked: Receiver<Asked>,
    _inbox: Inbox,
}

impl Tray for Shortcuts {
    fn has_icon(&self) -> bool {
        false
    }

    fn show(&mut self) -> bool {
        false
    }

    fn hide(&mut self) {}

    fn offer(&mut self, _: Vec<Offer>) {}

    fn asked(&mut self) -> Option<Asked> {
        self.asked.try_recv().ok()
    }
}

pub fn tray(dir: &Path, wake: impl Fn() + Clone + Send + Sync + 'static) -> Option<Box<dyn Tray>> {
    let (sender, asked) = channel();
    let inbox = Inbox::new(dir, move |wish| {
        if sender.send(Asked::Start(vec![wish])).is_ok() {
            wake();
        }
    });
    match inbox {
        Ok(inbox) => Some(Box::new(Shortcuts {
            asked,
            _inbox: inbox,
        })),
        Err(e) => {
            crate::log::note("listening to shortcuts", &e);
            None
        }
    }
}

/// In front of the clients for a shortcut, and after one was made. Not every
/// desktop shows what is on it, but all have a menu.
pub const SHORTCUT: &str = "Add to your applications menu, to start with";
pub const SHORTCUT_MADE: &str = "It’s in your applications menu";

/// None in the sandbox: what Steam would start there isn't in it.
pub fn steam_folders() -> Vec<PathBuf> {
    if flatpak::id().is_some() {
        return vec![];
    }
    [".steam/steam", ".local/share/Steam"]
        .map(|folder| games_home().join(folder))
        .into()
}

/// What starts Lodestone, when `exe` is this program.
pub fn opened_file(exe: &Path) -> Option<PathBuf> {
    Some(appdir::file(exe))
}

/// What has to come after that file.
pub fn opened_with(exe: &Path) -> &'static str {
    appdir::first_argument(exe).unwrap_or_default()
}

pub fn is_steam_open() -> bool {
    runs("steam")
}

/// The desktop's own menu isn't in the sandbox.
pub fn has_shortcuts() -> bool {
    flatpak::id().is_none()
}

/// `exe` is this program. The file is in the desktop's folder for this;
/// scripts/install-linux.sh removes it.
pub fn startup(exe: &Path) -> Box<dyn Startup> {
    if flatpak::id().is_some() {
        return Box::new(portal::PortalStartup {
            mark: settings_dir().join("starts-by-itself"),
        });
    }
    let config = settings_dir().with_file_name("autostart");
    let file = appdir::file(exe);
    let first = appdir::first_argument(exe);
    let entry = StartupFile {
        path: config.join("lodestone.desktop"),
        text: autostart_entry(&file, first),
    };
    // From a version that didn't write the argument, or from before the system
    // could mount an AppImage.
    let other = match first {
        Some(_) => None,
        None => Some(appdir::UNPACK),
    };
    Box::new(match autostart_entry(&file, other) {
        Ok(other) => entry.instead_of(&other),
        Err(_) => entry,
    })
}

/// `TryExec` keeps the desktop quiet once Lodestone is removed.
fn autostart_entry(exe: &Path, first: Option<&str>) -> Result<String, &'static str> {
    entry(exe, first, "Lodestone", "")
}

/// `first`, from [`appdir::first_argument`], and `args` have nothing to quote.
fn entry(exe: &Path, first: Option<&str>, name: &str, args: &str) -> Result<String, &'static str> {
    let first = first.map(|first| format!(" {first}")).unwrap_or_default();
    let exe = exe
        .to_str()
        .filter(|exe| !exe.contains(char::is_control))
        .ok_or("Lodestone’s folder has a name that the desktop can’t read")?;
    // Quoted for `Exec`, and then a text like any other in the file.
    let mut quoted = String::new();
    for c in exe.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    let quoted = quoted.replace('\\', r"\\");
    let plain = exe.replace('\\', r"\\");
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.replace('\\', r"\\");
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\"{first}{args}\nTryExec={plain}\nIcon=lodestone\n"
    ))
}

/// Opens a web or Steam address in the program the user has for it.
pub fn open_address(address: &str) -> std::io::Result<()> {
    open_with("xdg-open", address)
}

/// The XDG rules: a value that isn't a full path counts as not set.
fn xdg_base(value: Option<OsString>, default: &str) -> PathBuf {
    value
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(default))
}

fn xdg_dir(value: Option<OsString>, default: &str) -> PathBuf {
    xdg_base(value, default).join("lodestone")
}

/// Where the desktop looks for the programs of this user.
fn menu_dir(data_home: Option<OsString>) -> PathBuf {
    xdg_base(data_home, ".local/share").join("applications")
}

/// Where the desktop looks for `Icon=lodestone`, as scripts/install-linux.sh
/// has it.
fn icon_file(data_home: Option<OsString>) -> PathBuf {
    xdg_base(data_home, ".local/share").join("icons/hicolor/512x512/apps/lodestone.png")
}

pub fn settings_dir() -> PathBuf {
    xdg_dir(std::env::var_os("XDG_CONFIG_HOME"), ".config")
}

pub fn data_dir() -> PathBuf {
    xdg_dir(std::env::var_os("XDG_DATA_HOME"), ".local/share").join("games")
}

pub fn open_store() -> Box<dyn SecretStore> {
    Box::new(store::PasswordStore)
}

/// Only macOS has a helper for a game.
pub fn run_helper(_: &[std::ffi::OsString]) -> bool {
    false
}

/// Wayland lets no program bring another one to the front.
pub const CAN_SHOW: bool = false;

pub fn show(_: &Family) -> bool {
    false
}

/// No program may close the windows of another one.
pub fn close_windows(_: &Family) -> bool {
    false
}

/// Jagex's AppImage runs from a folder that it makes itself.
pub fn game_folders() -> Vec<PathBuf> {
    let temporary = std::fs::read_dir(std::env::temp_dir());
    let folders = temporary.into_iter().flatten().flatten().map(|f| f.path());
    let is_ours = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(".mount_RuneSc")
    };
    // In the Flatpak it unpacks itself in another one.
    let unpacked = flatpak::id().map(|_| flatpak::unpack_in());
    folders.filter(is_ours).chain(unpacked).collect()
}

/// The numbers of the game's own programs.
pub fn programs(family: &Family) -> Vec<i32> {
    let Some(group) = family.group() else {
        return vec![];
    };
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let in_group = all.filter_map(|process| {
        let stat = std::fs::read_to_string(process.path().join("stat")).ok()?;
        let pid = process.file_name().to_str()?.parse().ok()?;
        (running_in(&stat) == Some(group)).then(|| (pid, process.path().join("exe")))
    });
    let is_own = |(pid, exe): &(i32, PathBuf)| {
        // The one that was started may be the user's own, from a launch command.
        *pid == group || std::fs::read_link(exe).is_ok_and(|exe| super::is_of_a_game(&before(exe)))
    };
    in_group.filter(is_own).map(|(pid, _)| pid).collect()
}

/// The file of a program that was replaced while it runs, such as by an update.
fn before(program: PathBuf) -> PathBuf {
    let path = program.to_str();
    let path = path.and_then(|path| path.strip_suffix(" (deleted)"));
    path.map(PathBuf::from).unwrap_or(program)
}

/// Whether RuneScape runs, also when something else started it.
pub fn has_rs3_open(files: &[PathBuf]) -> bool {
    runs("rs2client") || files.iter().any(|file| is_in_use(file))
}

/// In a Flatpak only what this Lodestone started can be seen. Also when the
/// system doesn't tell.
fn runs(name: &str) -> bool {
    let Ok(all) = std::fs::read_dir("/proc") else {
        return true;
    };
    all.flatten()
        .filter_map(|process| std::fs::read_link(process.path().join("exe")).ok())
        .any(|program| before(program).file_name() == Some(name.as_ref()))
}

/// Whether any program has it open, also one that can't be seen from here.
fn is_in_use(file: &Path) -> bool {
    /// From Linux's `fcntl.h`.
    const F_SETSIG: libc::c_int = 10;
    let Ok(file) = std::fs::File::open(file) else {
        return false;
    };
    // Linux only gives this to who is alone with the file. Closing it gives it
    // back. Some file systems don't have it. Who opens it in between makes Linux
    // send a signal, which would end Lodestone if it wasn't one of no importance.
    // SAFETY: the file is open.
    let lease = unsafe {
        libc::fcntl(file.as_raw_fd(), F_SETSIG, libc::SIGURG);
        libc::fcntl(file.as_raw_fd(), libc::F_SETLEASE, libc::F_WRLCK)
    };
    lease != 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock
}

/// The process group in a line of `/proc/<pid>/stat`, unless it has ended.
fn running_in(stat: &str) -> Option<i32> {
    // The name of the program comes first, and can have anything in it.
    let mut rest = stat.rsplit_once(')')?.1.split_whitespace();
    let (state, _parent) = (rest.next()?, rest.next()?);
    (state != "Z").then(|| rest.next()?.parse().ok())?
}

pub fn system_launcher(stopper: &Stopper) -> Box<dyn Launcher> {
    Box::new(ManagedLauncher::new(
        data_dir().join("runelite"),
        HttpWeb::new().stopped_by(stopper),
        rs3::start,
        |_, _, _| Err(LaunchError::OldSchoolNotInstalled),
    ))
}

pub fn rs3_installer(stopper: &Stopper) -> Box<dyn Rs3Installer> {
    Box::new(rs3::AppImageInstaller::new(stopper))
}

pub fn old_school_installer(_stopper: &Stopper) -> Option<Box<dyn Rs3Installer>> {
    None
}

/// Java reads its options and file names in the locale's encoding.
pub fn java_can_read(text: &str) -> bool {
    text.is_ascii() || is_utf8_locale(|name| std::env::var(name).ok())
}

/// The first of these that is set decides.
fn is_utf8_locale(var: impl Fn(&str) -> Option<String>) -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .filter_map(var)
        .find(|v| !v.is_empty())
        .is_some_and(|v| {
            let v = v.to_ascii_lowercase();
            v.contains("utf-8") || v.contains("utf8")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_whoever_started_it() {
        let ours = std::env::current_exe().unwrap();
        assert!(runs(ours.file_name().unwrap().to_str().unwrap()));
        assert!(!runs("a-program-that-nobody-has"));
    }

    #[test]
    fn a_file_that_another_has_open_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("js5-1.jcache");
        std::fs::write(&file, "1").unwrap();
        assert!(!is_in_use(&file) && !is_in_use(&dir.path().join("none")));
        let mut other = std::process::Command::new("sleep")
            .arg("60")
            .stdin(std::fs::File::open(&file).unwrap())
            .spawn()
            .unwrap();
        assert!(is_in_use(&file));
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(!is_in_use(&file));
    }

    #[test]
    fn first_locale_variable_that_is_set_decides() {
        let check = |vars: &[(&str, &str)]| {
            is_utf8_locale(|name| {
                let found = vars.iter().find(|(n, _)| *n == name);
                found.map(|(_, value)| (*value).to_owned())
            })
        };
        assert!(check(&[("LANG", "nl_NL.UTF-8")]));
        assert!(check(&[("LC_ALL", ""), ("LANG", "en_US.utf8")]));
        assert!(!check(&[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")]));
        assert!(!check(&[("LANG", "nl_NL")]));
        assert!(!check(&[]));
        assert!(java_can_read("/home/someone"));
    }

    #[test]
    fn a_program_that_ended_is_in_no_group() {
        assert_eq!(running_in("7 (java) S 1 42 42 0"), Some(42));
        assert_eq!(running_in("7 (odd) name) 9) R 1 42 42 0"), Some(42));
        assert_eq!(running_in("7 (java) Z 1 42 42 0"), None);
        assert_eq!(running_in(""), None);
    }

    #[test]
    fn a_java_that_was_updated_meanwhile_is_still_one() {
        for path in ["/usr/bin/java (deleted)", "/usr/bin/java"] {
            assert_eq!(before(path.into()), Path::new("/usr/bin/java"));
        }
    }

    #[test]
    fn autostart_entries_survive_odd_folders() {
        let entry = autostart_entry(Path::new("/home/a b/lodestone"), None).unwrap();
        assert!(entry.contains("\nExec=\"/home/a b/lodestone\"\n"));
        assert!(entry.contains("\nTryExec=/home/a b/lodestone\n"));
        let entry = autostart_entry(Path::new(r"/100%/$x\y"), None).unwrap();
        assert!(entry.contains(r#"Exec="/100%%/\\$x\\\\y""#), "{entry}");
        assert!(entry.contains(r"TryExec=/100%/$x\\y"), "{entry}");
        assert!(autostart_entry(Path::new("/a\nExec=evil"), None).is_err());
        let unpacked = autostart_entry(Path::new("/a.AppImage"), Some(appdir::UNPACK));
        assert!(
            unpacked.unwrap().contains(
                "\nExec=\"/a.AppImage\" --appimage-extract-and-run\nTryExec=/a.AppImage\n"
            )
        );
    }

    #[test]
    fn xdg_folders_must_be_full_paths() {
        assert_eq!(
            xdg_dir(Some("/x/conf".into()), ".config"),
            PathBuf::from("/x/conf/lodestone")
        );
        let default = std::env::home_dir().unwrap().join(".config/lodestone");
        for unset in [None, Some("".into()), Some("relative".into())] {
            assert_eq!(xdg_dir(unset, ".config"), default);
        }
    }
}
