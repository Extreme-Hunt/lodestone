//! Windows: DPAPI-encrypted logins, Authenticode signatures, and Lodestone's
//! own copy of RuneLite.

mod front;
mod graphics;
mod launch;
pub mod login;
mod registry;
mod shortcut;
mod startup;
mod store;
mod tray;
pub mod update;
mod verify;

pub use front::show;
use front::{close_windows, programs};
pub use graphics::{graphics, use_graphics};
pub use shortcut::make as make_shortcut;
pub use tray::summon;

use std::ffi::OsString;
use std::fs::{File, OpenOptions, TryLockError};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    ERROR_SHARING_VIOLATION, FILETIME, INVALID_HANDLE_VALUE, STILL_ACTIVE,
};
use windows_sys::Win32::Globalization::{
    CP_ACP, CP_UTF8, GetACP, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
    QueryInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_SUSPENDED, GetExitCodeProcess, OpenProcess,
    OpenThread, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    ResumeThread, THREAD_SUSPEND_RESUME, TerminateProcess,
};
use windows_sys::Win32::System::Time::SystemTimeToFileTime;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL, SystemParametersInfoW,
};
use windows_sys::core::BOOL;

use crate::clients::ahead::Stopper;
use crate::clients::download::HttpWeb;
use crate::clients::managed::ManagedLauncher;
use crate::clients::rs3::install::{FetchInstaller, Layout, Part};
use crate::clients::{Launcher, Program, Rs3Installer};
use crate::startup::Startup;
use crate::store::SecretStore;
use crate::tray::Tray;

pub const STORE_MESSAGE: &str =
    "Windows couldn't read or save this login — restart Lodestone and try again";
/// The program in the folder of a Java.
pub const JAVA_PROGRAM: &str = "bin/java.exe";
/// Whether quitting can end Lodestone before its window has closed.
pub const QUITS_AT_ONCE: bool = false;
/// For when Lodestone was told to start by itself and doesn't.
pub const STARTUP_HINT: Option<&str> = None;
pub const LOGIN_START_MESSAGE: &str = "The sign-in window couldn't start — try again. If it keeps failing, install Microsoft's WebView2 Runtime";
pub const CAN_SHOW: bool = true;
pub const HAS_GRAPHICS: bool = true;
/// Below the choice of a graphics card.
pub const GRAPHICS_HINT: &str = "For games that you start from now on. A choice that you made for a game in Windows itself stays as it is.";
pub const CHOOSES_RUNELITE: bool = false;
pub const RS3_ENTRY: &str = "RuneScape.exe";
pub const RS3_DOWNLOAD_SIZE: &str = "~6 MB";

const RS3: Layout = Layout {
    parts: &[Part {
        name: RS3_ENTRY,
        verify: verify::verify_jagex,
    }],
    manifest_url: "https://jagex.akamaized.net/direct6/runescape-win/runescape-win.json",
};

/// Jagex's own client, next to RuneLite.
pub const OLD_SCHOOL: Option<Program> = Some(Program {
    entry: OLD_SCHOOL_ENTRY,
    download_size: "~20 MB",
});
const OLD_SCHOOL_ENTRY: &str = "osclient.exe";
/// The client loads it from its own folder.
const DISCORD_LIBRARY: &str = "discord_game_sdk.dll";

const OLD_SCHOOL_LAYOUT: Layout = Layout {
    parts: &[
        Part {
            name: OLD_SCHOOL_ENTRY,
            verify: verify::verify_jagex,
        },
        Part {
            name: DISCORD_LIBRARY,
            verify: verify::verify_discord,
        },
    ],
    manifest_url: "https://jagex.akamaized.net/direct6/osrs-win/osrs-win.json",
};

/// Java and RuneScape are ordinary programs here: nothing beyond the shared
/// list can inject code into them.
#[cfg(test)]
pub const INJECTION_EXAMPLES: [&str; 0] = [];

pub fn is_injection_var(_name: &str) -> bool {
    false
}

/// `%LOCALAPPDATA%`: logins are bound to this computer, so nothing here may
/// roam to another one.
fn base_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            std::env::home_dir()
                .unwrap_or_default()
                .join("AppData\\Local")
        })
        .join("Lodestone")
}

pub fn settings_dir() -> PathBuf {
    base_dir()
}

pub fn data_dir() -> PathBuf {
    base_dir().join("games")
}

pub fn cache_dir() -> PathBuf {
    base_dir().join("cache")
}

/// Where the user has installed it.
pub fn steam_folders() -> Vec<PathBuf> {
    let folder = registry::text(r"Software\Valve\Steam", "SteamPath".as_ref());
    folder.map(PathBuf::from).into_iter().collect()
}

pub fn is_steam_open() -> bool {
    runs("steam.exe")
}

/// What starts Lodestone, when `exe` is this program.
pub fn opened_file(exe: &Path) -> Option<PathBuf> {
    Some(exe.to_owned())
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

pub const HAS_TRAY: bool = true;

pub fn tray(dir: &Path, wake: impl Fn() + Clone + Send + Sync + 'static) -> Option<Box<dyn Tray>> {
    Some(Box::new(tray::SystemTray::new(dir, wake)))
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

/// `exe` is this program.
pub fn startup(exe: &Path) -> Box<dyn Startup> {
    Box::new(startup::RunList::new(exe))
}

/// Days since 1 January 1970, in the time zone of the computer.
pub fn local_day() -> i64 {
    /// From 1 January 1601, where Windows starts counting.
    const DAYS_BEFORE: i64 = 134_774;
    const IN_A_DAY: i64 = 24 * 60 * 60 * 10_000_000;
    // SAFETY: both are plain numbers, and each call only writes to its last
    // argument.
    let time = unsafe {
        let mut now = std::mem::zeroed();
        let mut time: FILETIME = std::mem::zeroed();
        GetLocalTime(&mut now);
        SystemTimeToFileTime(&now, &mut time);
        time
    };
    let time = (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime);
    time / IN_A_DAY - DAYS_BEFORE
}

/// Whether the system is set to show less movement.
pub fn wants_less_motion() -> bool {
    let mut has_animations: BOOL = 1;
    let to = (&raw mut has_animations).cast();
    // SAFETY: this question writes one BOOL. Without an answer it stays 1.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, to, 0) };
    has_animations == 0
}

/// Opens a web or Steam address in the program the user has for it.
pub fn open_address(address: &str) -> std::io::Result<()> {
    let (verb, address) = (wide("open".as_ref()), wide(address.as_ref()));
    // SAFETY: both texts end with a zero and outlive the call; the other
    // pointers may be null.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            address.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // Not a real handle: up to 32 is an error code.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(std::io::Error::other("no program opens this address"))
    }
}

/// Folders in the user profile are already closed to other users.
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

/// Creates a new file. Fails if anything, including a link, is there.
pub fn create_file(path: &Path, _executable: bool) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// The same. The folders of the user are private already.
pub fn create_private_file(path: &Path) -> std::io::Result<File> {
    create_file(path, false)
}

/// Whether another program holds a lock on this file, as Java's file locks do.
pub fn is_locked(path: &Path) -> bool {
    let file = OpenOptions::new().write(true).open(path);
    // Ours goes when the file is closed.
    file.is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

/// Without a visible console. RuneLite starts a second, console Java, which
/// takes over this hidden one instead of opening a black window.
pub fn detach(cmd: &mut Command) {
    cmd.creation_flags(DETACHED);
}

const DETACHED: u32 = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;

/// All threads or programs of this moment.
fn list(kind: u32) -> std::io::Result<OwnedHandle> {
    // SAFETY: a new handle that nothing else closes, unless it is invalid.
    unsafe {
        let all = CreateToolhelp32Snapshot(kind, 0);
        if all == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(all))
    }
}

/// Whether a program with this name runs. Also when Windows doesn't tell.
fn runs(name: &str) -> bool {
    let Ok(all) = list(TH32CS_SNAPPROCESS) else {
        return true;
    };
    let mut program = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: a valid handle, and `program` says its own size.
    let mut is_one = unsafe { Process32FirstW(all.as_raw_handle(), &mut program) };
    while is_one != 0 {
        let this = program.szExeFile.split(|unit| *unit == 0).next();
        if String::from_utf16_lossy(this.unwrap_or_default()).eq_ignore_ascii_case(name) {
            return true;
        }
        // SAFETY: as above.
        is_one = unsafe { Process32NextW(all.as_raw_handle(), &mut program) };
    }
    false
}

/// Lets a program go on that was started with `CREATE_SUSPENDED`. It has one
/// thread then, which Rust doesn't give us.
fn resume(program: u32) -> std::io::Result<()> {
    let all = list(TH32CS_SNAPTHREAD)?;
    let mut thread = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: a valid handle, and `thread` says its own size.
    let mut is_one = unsafe { Thread32First(all.as_raw_handle(), &mut thread) };
    while is_one != 0 {
        if thread.th32OwnerProcessID == program {
            // SAFETY: returns a handle of our own, or null.
            let handle = unsafe {
                let handle = OpenThread(THREAD_SUSPEND_RESUME, 0, thread.th32ThreadID);
                if handle.is_null() {
                    return Err(std::io::Error::last_os_error());
                }
                OwnedHandle::from_raw_handle(handle)
            };
            // SAFETY: a valid handle with the right for this.
            return match unsafe { ResumeThread(handle.as_raw_handle()) } {
                u32::MAX => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            };
        }
        // SAFETY: as above.
        is_one = unsafe { Thread32Next(all.as_raw_handle(), &mut thread) };
    }
    Err(std::io::Error::other("the program has no thread"))
}

/// A program and everything it starts.
pub struct Family {
    job: Option<OwnedHandle>,
    /// The one that was started.
    first: u32,
}

impl Family {
    /// Starts it on its own, so that it goes on when Lodestone closes. It only
    /// runs once it belongs to the family: a quick one could start others
    /// before that, and Stop wouldn't find those.
    pub fn start(cmd: &mut Command) -> std::io::Result<(Child, Self)> {
        cmd.creation_flags(DETACHED | CREATE_SUSPENDED);
        let mut child = cmd.spawn()?;
        let family = Self::of(&child);
        if let Err(e) = resume(child.id()) {
            let _ = child.kill();
            return Err(e);
        }
        Ok((child, family))
    }

    fn of(child: &Child) -> Self {
        // SAFETY: plain calls with valid handles.
        let job = unsafe {
            let job = CreateJobObjectW(null(), null());
            (!job.is_null()).then(|| OwnedHandle::from_raw_handle(job))
        };
        let job = job.filter(|job| {
            // SAFETY: the same.
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0 }
        });
        let first = child.id();
        Self { job, first }
    }

    pub fn is_running(&self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let mut now = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: `now` has the size that is passed and outlives the call.
        let known = unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut now).cast(),
                size_of_val(&now) as u32,
                null_mut(),
            )
        };
        known != 0 && now.ActiveProcesses > 0
    }

    /// The same, without what was only opened from the game.
    pub fn is_playing(&self) -> bool {
        !self.own().is_empty()
    }

    /// Asks the game to close.
    pub fn close(&self) {
        let own = self.own();
        if !close_windows(&own) {
            self.end();
        }
    }

    pub fn end(&self) {
        for id in self.own() {
            let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
            // Its number may be that of another program by now.
            let ours = open(id, access).filter(|program| self.has(program));
            if let Some(program) = ours {
                // SAFETY: a valid handle. It may have just ended.
                unsafe { TerminateProcess(program.as_raw_handle(), 1) };
            }
        }
    }

    /// Also what doesn't belong to the game itself.
    pub fn end_all(&self) {
        if let Some(job) = &self.job {
            // SAFETY: a valid handle. All of it may have just ended.
            unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
        }
    }

    /// `end` leaves a program no choice already.
    pub fn kill(&self) {
        self.end();
    }

    fn has(&self, program: &OwnedHandle) -> bool {
        let Some(job) = &self.job else {
            // Only the first one, whose number stays taken while it is waited for.
            return true;
        };
        let mut is_in = 0;
        // SAFETY: valid handles, and `is_in` outlives the call.
        let known =
            unsafe { IsProcessInJob(program.as_raw_handle(), job.as_raw_handle(), &mut is_in) };
        known != 0 && is_in != 0
    }

    /// The game's own programs.
    fn own(&self) -> Vec<u32> {
        let Some(job) = &self.job else {
            let first = Some(self.first).filter(|id| is_going(*id));
            return first.into_iter().collect();
        };
        let mut all = programs(job);
        // The first one may be the user's own, from a launch command.
        all.retain(|id| {
            *id == self.first || program_of(*id).is_some_and(|p| super::is_of_a_game(&p))
        });
        all
    }
}

fn is_going(id: u32) -> bool {
    let Some(program) = open(id, PROCESS_QUERY_LIMITED_INFORMATION) else {
        return false;
    };
    let mut code = 0;
    // SAFETY: a valid handle, and `code` outlives the call.
    let known = unsafe { GetExitCodeProcess(program.as_raw_handle(), &mut code) };
    known != 0 && code == STILL_ACTIVE as u32
}

fn open(id: u32, access: u32) -> Option<OwnedHandle> {
    // SAFETY: returns a handle of our own, or null.
    unsafe {
        let program = OpenProcess(access, 0, id);
        (!program.is_null()).then(|| OwnedHandle::from_raw_handle(program))
    }
}

/// The file that a program was started from.
fn program_of(id: u32) -> Option<PathBuf> {
    let program = open(id, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: `path` has room for `length` units.
    let known = unsafe {
        QueryFullProcessImageNameW(program.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
    };
    (known != 0).then(|| OsString::from_wide(&path[..length as usize]).into())
}

/// Jagex's launchers keep their games here.
pub fn game_folders() -> Vec<PathBuf> {
    vec![jagex_dir()]
}

/// Where Jagex's games keep their files.
pub fn jagex_dir() -> PathBuf {
    let shared = std::env::var_os("ProgramData").map(PathBuf::from);
    shared
        .unwrap_or_else(|| r"C:\ProgramData".into())
        .join("Jagex")
}

/// Whether RuneScape runs: it has most of these open then.
pub fn has_rs3_open(files: &[PathBuf]) -> bool {
    let is_open = |file: &PathBuf| {
        // Only works when nobody else has it open.
        let alone = OpenOptions::new().write(true).share_mode(0).open(file);
        let in_use = Some(ERROR_SHARING_VIOLATION as i32);
        alone.is_err_and(|e| e.raw_os_error() == in_use)
    };
    files.iter().any(is_open)
}

/// Whether the system ended the program for a fault.
pub fn is_crash(status: &ExitStatus) -> bool {
    /// Errors of Windows itself. A program that ends with -1 isn't one.
    const ERRORS: std::ops::RangeInclusive<u32> = 0xC000_0000..=0xCFFF_FFFF;
    /// `STATUS_CONTROL_C_EXIT`, for one that was told to end.
    const TOLD: u32 = 0xC000_013A;
    status
        .code()
        .is_some_and(|code| ERRORS.contains(&(code as u32)) && code as u32 != TOLD)
}

/// A zero-terminated UTF-16 copy for the Windows API.
fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// Java reads its options in the ANSI code page. Anything that page can't
/// hold would silently turn into another path.
pub fn java_can_read(text: &str) -> bool {
    // UTF-8 holds every letter, and Windows refuses the question below for it.
    // SAFETY: takes no arguments and only returns a number.
    if text.is_empty() || unsafe { GetACP() } == CP_UTF8 {
        return true;
    }
    let text: Vec<u16> = text.encode_utf16().collect();
    let Ok(len) = i32::try_from(text.len()) else {
        return false;
    };
    let mut lossy = 0;
    // SAFETY: `text` holds `len` units; no output buffer is given, so only
    // the size and the "used a default character" flag are written.
    let size = unsafe {
        WideCharToMultiByte(
            CP_ACP,
            WC_NO_BEST_FIT_CHARS,
            text.as_ptr(),
            len,
            null_mut(),
            0,
            null(),
            &mut lossy,
        )
    };
    size > 0 && lossy == 0
}

pub fn open_store() -> Box<dyn SecretStore> {
    Box::new(store::DpapiStore::new(base_dir().join("accounts")))
}

/// Only macOS has a helper for a game.
pub fn run_helper(_: &[std::ffi::OsString]) -> bool {
    false
}

pub fn system_launcher(stopper: &Stopper) -> Box<dyn Launcher> {
    Box::new(ManagedLauncher::new(
        data_dir().join("runelite"),
        HttpWeb::new().stopped_by(stopper),
        launch::start_rs3,
        launch::start_old_school,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_runs_is_found() {
        let ours = std::env::current_exe().unwrap();
        assert!(runs(ours.file_name().unwrap().to_str().unwrap()));
        assert!(!runs("a-program-that-nobody-has.exe"));
    }

    #[test]
    fn a_file_that_runescape_uses_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let files = ["1", "2"].map(|name| dir.path().join(name));
        files.iter().for_each(|f| std::fs::write(f, "x").unwrap());
        assert!(!has_rs3_open(&files));
        let used = std::fs::File::open(&files[1]).unwrap();
        assert!(has_rs3_open(&files));
        drop(used);
        assert!(!has_rs3_open(&files));
        assert!(!has_rs3_open(&[dir.path().join("none")]));
    }

    #[test]
    fn java_reads_plain_paths_but_not_every_letter() {
        assert!(java_can_read("C:\\Users\\Some One"));
        assert!(java_can_read(""));
        // No ANSI code page holds both of these (UTF-8 does).
        // SAFETY: takes no arguments and only returns a number.
        let utf8 = unsafe { GetACP() } == CP_UTF8;
        assert_eq!(java_can_read("C:\\Users\\Жук\\日本"), utf8);
    }

    #[test]
    fn folders_are_under_local_app_data() {
        assert!(settings_dir().is_absolute());
        assert!(settings_dir().ends_with("Lodestone"));
        assert!(data_dir().starts_with(settings_dir()));
    }

    #[test]
    #[ignore = "downloads ~26 MB from Jagex's CDN"]
    fn live_installs_verify() {
        use crate::clients::rs3::install::tests::live;
        live(rs3_installer(&Stopper::default()).as_ref(), &[RS3_ENTRY]);
        let old_school = old_school_installer(&Stopper::default()).unwrap();
        live(old_school.as_ref(), &[OLD_SCHOOL_ENTRY, DISCORD_LIBRARY]);
    }
}
