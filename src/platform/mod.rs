//! Everything that differs per system. Each system's module exports the same
//! items, so the rest of the code has no `cfg(target_os)` of its own.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// For shortcuts.
#[cfg(unix)]
mod inbox;
#[cfg(not(target_os = "linux"))]
mod menu;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use windows as system;

pub use system::{
    CAN_SHOW, CHOOSES_RUNELITE, Family, GRAPHICS_HINT, HAS_GRAPHICS, HAS_TRAY, JAVA_PROGRAM,
    LOGIN_START_MESSAGE, OLD_SCHOOL, QUITS_AT_ONCE, RS3_DOWNLOAD_SIZE, RS3_ENTRY, SHORTCUT,
    SHORTCUT_MADE, STARTUP_HINT, STORE_MESSAGE, app_id, cache_dir, create_file, create_private_dir,
    create_private_file, data_dir, games_home, graphics, has_rs3_open, has_shortcuts, is_crash,
    is_injection_var, is_locked, is_steam_open, is_updated_by_system, jagex_dir, java_can_read,
    local_day, login, make_shortcut, old_school_installer, open_address, open_store, opened_file,
    opened_with, rs3_installer, run_helper, settings_dir, show, startup, steam_folders, summon,
    system_launcher, tray, update, use_graphics, wants_less_motion,
};

#[cfg(test)]
pub use system::INJECTION_EXAMPLES;

/// Windows gives these names to devices, whatever the ending or case.
pub fn is_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let numbered = |prefix: &str| {
        let rest = stem
            .get(..3)
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .and_then(|_| stem.get(3..));
        rest.is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    };
    ["con", "prn", "aux", "nul"]
        .iter()
        .any(|r| stem.eq_ignore_ascii_case(r))
        || numbered("com")
        || numbered("lpt")
}

/// Whether this program belongs to a game itself. A browser that was opened
/// from the game doesn't.
#[cfg(not(target_os = "macos"))]
fn is_of_a_game(program: &std::path::Path) -> bool {
    // RuneLite goes on with the Java that started it, which can be the user's.
    let name = program.file_stem().unwrap_or_default();
    if ["java", "javaw"]
        .iter()
        .any(|java| name.eq_ignore_ascii_case(java))
    {
        return true;
    }
    let home = games_home();
    let own = [".runelite", "hdos", "Jagex"].map(|name| home.join(name));
    let folders = own.into_iter().chain([data_dir()]);
    #[cfg(test)]
    let folders = folders.chain([test_games()]);
    is_in(program, folders.chain(system::game_folders()))
}

#[cfg(not(target_os = "macos"))]
fn is_in(program: &std::path::Path, folders: impl Iterator<Item = std::path::PathBuf>) -> bool {
    // The system gives the real path of a program.
    let real = |path: std::path::PathBuf| path.canonicalize().unwrap_or(path);
    let program = real(program.to_path_buf());
    folders.map(real).any(|folder| program.starts_with(folder))
}

/// What tests start from here counts as a game.
#[cfg(all(test, not(target_os = "macos")))]
pub fn test_games() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("lodestone-test-games-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_browser_is_not_part_of_a_game() {
        let of_a_game = |path: std::path::PathBuf| is_of_a_game(&path);
        assert!(of_a_game(data_dir().join("runelite/java/bin/java")));
        assert!(of_a_game(games_home().join("hdos/jre/bin/java")));
        // RuneLite may run on a Java of the user.
        for java in ["java", "javaw.exe", "Java.exe"] {
            assert!(of_a_game(std::env::temp_dir().join(java)), "{java}");
        }
        assert!(!of_a_game(games_home().join("firefox/firefox")));
        assert!(!of_a_game("/usr/lib/firefox/firefox".into()));
        assert!(!of_a_game(std::env::current_exe().unwrap()));
    }

    #[test]
    fn the_local_day_is_at_most_one_from_that_of_greenwich() {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        let greenwich = (now / (24 * 60 * 60)) as i64;
        assert!((local_day() - greenwich).abs() <= 1, "{}", local_day());
    }

    #[test]
    fn windows_device_names_are_recognised() {
        for name in ["CON", "nul", "Aux.txt", "com1", "LPT9.tar.gz", "con "] {
            assert!(is_reserved_name(name), "{name}");
        }
        for name in ["", "Con Man", "COM", "COM0", "COM10", "Zezima", "éé1"] {
            assert!(!is_reserved_name(name), "{name}");
        }
    }
}

#[cfg(unix)]
mod unix {
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::process::CommandExt;
    use std::os::unix::process::ExitStatusExt;
    use std::path::Path;
    use std::process::{Child, Command, ExitStatus, Stdio};

    use rustix::process::{Pid, Signal, kill_process, kill_process_group, test_kill_process_group};

    use crate::shortcut::Wish;

    /// Creates `dir` readable by this user only.
    pub fn create_private_dir(dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    }

    /// Creates a new file. Fails if anything, including a link, is there.
    pub fn create_file(path: &Path, executable: bool) -> io::Result<File> {
        create_with(path, if executable { 0o755 } else { 0o644 })
    }

    /// The same, readable by this user only.
    pub fn create_private_file(path: &Path) -> io::Result<File> {
        create_with(path, 0o600)
    }

    fn create_with(path: &Path, mode: u32) -> io::Result<File> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(path)?;
        // Defeat the umask so the mode is exactly as declared.
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        Ok(file)
    }

    /// Whether another program holds a lock on this file, as Java's file locks
    /// do.
    pub fn is_locked(path: &Path) -> bool {
        use rustix::fs::{FlockOperation, fcntl_lock};
        use rustix::io::Errno;
        let Ok(file) = OpenOptions::new().write(true).open(path) else {
            return false;
        };
        // Ours goes when the file is closed. Any other error, such as on a
        // disk without locks, says nothing.
        let lock = fcntl_lock(&file, FlockOperation::NonBlockingLockExclusive);
        matches!(lock, Err(Errno::ACCESS | Errno::AGAIN))
    }

    /// Days since 1 January 1970, in the time zone of the computer.
    pub fn local_day() -> i64 {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        let now = now.as_secs() as libc::time_t;
        unsafe extern "C" {
            /// Not in `libc`.
            fn tzset();
        }
        // SAFETY: all zeroes is a valid `tm`, and `localtime_r` only writes there.
        let ahead = unsafe {
            // Otherwise Linux keeps the time zone of when Lodestone started.
            tzset();
            let mut local: libc::tm = std::mem::zeroed();
            // Without an answer this stays UTC.
            libc::localtime_r(&now, &mut local);
            local.tm_gmtoff
        };
        (now as i64 + ahead as i64).div_euclid(24 * 60 * 60)
    }

    /// Many Linux desktops have no tray or can't hide a window, and on macOS
    /// the Dock couldn't bring a hidden one back.
    pub const HAS_TRAY: bool = false;

    /// Only a shortcut: neither system lets one program open the window of
    /// another everywhere.
    pub fn summon(dir: &Path, wish: Option<&Wish>) -> bool {
        wish.is_some_and(|wish| super::inbox::send(dir, wish))
    }

    /// In its own process group, so signals to Lodestone don't reach it.
    #[cfg(not(target_os = "macos"))]
    pub fn detach(cmd: &mut Command) {
        cmd.process_group(0);
    }

    /// In a session of its own, which is also a process group. In Lodestone's
    /// session, the whole group would end when Lodestone closes: the system
    /// hangs up a group that is left alone with a held program in it, and
    /// RuneScape has one (see `rs3_game`).
    #[cfg(target_os = "macos")]
    pub fn detach(cmd: &mut Command) {
        // SAFETY: between fork and exec it only makes this one system call.
        unsafe {
            cmd.pre_exec(|| Ok(rustix::process::setsid().map(drop)?));
        }
    }

    /// A program and everything it starts.
    pub struct Family(Option<Pid>);

    impl Family {
        /// Starts it on its own, so that it goes on when Lodestone closes.
        pub fn start(cmd: &mut Command) -> io::Result<(Child, Self)> {
            super::system::detach(cmd);
            let child = cmd.spawn()?;
            let family = Self::of(&child);
            Ok((child, family))
        }

        pub fn of(child: &Child) -> Self {
            Self(Some(Pid::from_child(child)))
        }

        pub fn group(&self) -> Option<i32> {
            self.0.map(Pid::as_raw_nonzero).map(i32::from)
        }

        pub fn is_running(&self) -> bool {
            self.0
                .is_some_and(|group| test_kill_process_group(group).is_ok())
        }

        /// The same, without what was only opened from the game.
        pub fn is_playing(&self) -> bool {
            // On macOS the system opens those, outside the group.
            self.is_running()
                && (cfg!(target_os = "macos") || !super::system::programs(self).is_empty())
        }

        /// Asks the game to close.
        pub fn close(&self) {
            if !super::system::close_windows(self) {
                self.end();
            }
        }

        /// Without a question to the user.
        pub fn end(&self) {
            self.signal(Signal::TERM);
        }

        /// Also what doesn't belong to the game itself.
        pub fn end_all(&self) {
            if let Some(group) = self.0 {
                // It may have just ended.
                let _ = kill_process_group(group, Signal::TERM);
            }
        }

        /// For a game that doesn't listen.
        pub fn kill(&self) {
            self.signal(Signal::KILL);
        }

        fn signal(&self, signal: Signal) {
            for pid in super::system::programs(self) {
                if let Some(pid) = Pid::from_raw(pid) {
                    // It may have just ended.
                    let _ = kill_process(pid, signal);
                }
            }
        }
    }

    /// Whether the system ended the program for a fault.
    pub fn is_crash(status: &ExitStatus) -> bool {
        let faults = [
            libc::SIGABRT,
            libc::SIGBUS,
            libc::SIGFPE,
            libc::SIGILL,
            libc::SIGSEGV,
            libc::SIGTRAP,
        ];
        status.signal().is_some_and(|s| faults.contains(&s))
    }

    /// Runs the system's own command for opening an address.
    pub fn open_with(program: &str, address: &str) -> io::Result<()> {
        let status = Command::new(program)
            .arg(address)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("no program opens this address"))
        }
    }

    pub mod login {
        use std::time::Duration;

        /// How often to check whether Lodestone is still running.
        const PARENT_POLL: Duration = Duration::from_secs(1);

        /// The parent has gone when we were given another one since `start`.
        fn parent_gone(start: u32, now: u32) -> bool {
            now != start || now == 1
        }

        /// If Lodestone quits mid-sign-in, close the login window too: nobody
        /// is left to read the reply. Exits without writing anything.
        pub fn watch_parent() {
            let start = std::os::unix::process::parent_id();
            let spawned = std::thread::Builder::new()
                .name("parent-watch".into())
                .spawn(move || {
                    loop {
                        if parent_gone(start, std::os::unix::process::parent_id()) {
                            std::process::exit(1);
                        }
                        std::thread::sleep(PARENT_POLL);
                    }
                });
            if spawned.is_err() {
                std::process::exit(1);
            }
        }

        /// The helper watches its parent itself, so there is nothing to hold.
        pub fn tie_to_us(_helper: &std::process::Child) -> std::io::Result<()> {
            Ok(())
        }

        #[cfg(test)]
        mod tests {
            use super::parent_gone;

            #[test]
            fn parent_gone_only_when_reparented() {
                assert!(!parent_gone(4242, 4242));
                assert!(parent_gone(4242, 1), "reparented to init");
                assert!(parent_gone(4242, 777), "reparented to a subreaper");
                assert!(parent_gone(1, 1), "already orphaned at start");
            }
        }
    }
}
