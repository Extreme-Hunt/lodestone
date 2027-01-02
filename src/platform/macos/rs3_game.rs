//! Runs RuneScape 3 from an app of its own for each character.
//!
//! `RuneScape.app` is only a launcher. It downloads the game to its home folder
//! and starts it there, outside any app, and the Dock forgets such a program
//! when it restarts. So the launcher gets a home folder in which the place of
//! the game is inside an app. It starts the game through a link, which the Dock
//! doesn't count either. That start is held, and the same one is done by the
//! real path. The launcher and the held game stay until the game ends, because
//! the game talks to its launcher, which keeps the size of the window.
//!
//! This is the work of a small program next to Lodestone: Lodestone itself with
//! `HELPER` as its first argument. It stays when Lodestone closes.

use std::ffi::{OsStr, OsString, c_int, c_uint, c_void};
use std::fs::File;
use std::io::Result;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, SystemTime};

use rustix::fs::{FlockOperation, flock};
use rustix::process::{Pid, Signal, kill_process};

use super::consts::RS3_EXE;
use super::copies::{is_in_use, program_of, programs_in};
use super::front::{is_stopped, started};
use super::launch::HOME_OVERRIDE;
use crate::clients::launch::{LaunchIdentity, base_command};
use crate::clients::rs3::World;
use crate::log;

const HELPER: &str = "--rs3-game";
const GAME_APP: &str = "RuneScape.app";
const GAME_EXE: &str = "Contents/MacOS/rs2client";
/// Of the launcher, and at the same place in the game's app.
const ICON: &str = "Contents/Resources/RuneScape.icns";
/// The launcher's home folder, next to the app.
const HOME: &str = "rs3-home";
const LOOK: Duration = Duration::from_millis(30);
/// How long the launcher gets to end by itself after the game.
const LAUNCHER_ENDS: Duration = Duration::from_secs(8);
/// A game that was just closed needs this long at most.
const CLOSING: Duration = Duration::from_secs(12);

const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>rs2client</string>
	<key>CFBundleIconFile</key>
	<string>RuneScape.icns</string>
	<key>CFBundleIdentifier</key>
	<string>local.lodestone.rs3-game</string>
	<key>CFBundleName</key>
	<string>RuneScape</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>NSHighResolutionCapable</key>
	<true/>
</dict>
</plist>
"#;

/// Starts the helper, `exe`, for the installed launcher `app`.
pub fn command(
    exe: &Path,
    app: &Path,
    folder: &Path,
    id: &LaunchIdentity,
    world: World,
) -> Command {
    let mut cmd = base_command(exe, id);
    // Only RuneLite gets one.
    cmd.env_remove(HOME_OVERRIDE);
    cmd.arg(HELPER).arg(app).arg(folder);
    cmd.args(["--configURI", world.config_uri()]);
    cmd
}

/// Whether Lodestone was started as the helper. If so, its work is done.
pub fn run_helper(args: &[OsString]) -> bool {
    let [first, app, folder, rest @ ..] = args else {
        return false;
    };
    if first != HELPER {
        return false;
    }
    log::start(&super::settings_dir());
    if let Err(e) = run(app.as_ref(), folder.as_ref(), &super::games_home(), rest) {
        log::note("running RuneScape", &e);
        // Lodestone tells the user when that is right after the start.
        std::process::exit(1);
    }
    true
}

fn well(status: ExitStatus) -> Result<()> {
    if status.success() {
        return Ok(());
    }
    Err(std::io::Error::other(status.to_string()))
}

/// Returns when the game has ended, with an error if it didn't end well.
fn run(app: &Path, folder: &Path, user_home: &Path, args: &[OsString]) -> Result<()> {
    let start = |home: &Path| start(&app.join(RS3_EXE), args, home);
    // Held until the end, so that a second game doesn't replace the first one.
    let _only = match prepare(app, folder, user_home).and_then(|()| only_one(folder)) {
        Ok(Some(lock)) => lock,
        Ok(None) => return start(user_home)?.wait().and_then(well),
        Err(e) => {
            log::note("preparing an app for RuneScape", &e);
            return start(user_home)?.wait().and_then(well);
        }
    };
    let file = std::fs::canonicalize(folder)?.join(GAME_APP).join(GAME_EXE);
    let mut launcher = start(&folder.join(HOME))?;
    let Some((held, game_args)) = wait_for_game(&mut launcher, &file)? else {
        return launcher.wait().and_then(well);
    };
    kill_process(held.pid, Signal::STOP)?;
    let mut game = match self::start(&file, &game_args, user_home) {
        Ok(game) => game,
        Err(e) => {
            log::note("starting RuneScape from its own app", &e);
            // Then that one is the game.
            kill_process(held.pid, Signal::CONT)?;
            return launcher.wait().and_then(well);
        }
    };
    let ended = game.wait();
    // The launcher may still save something.
    std::thread::sleep(Duration::from_secs(1));
    held.end();
    end(&mut launcher)?;
    ended.and_then(well)
}

/// The launcher or the game, with only its home folder changed. What they
/// print goes where that of the helper goes.
fn start(exe: &Path, args: &[OsString], home: &Path) -> Result<Child> {
    Command::new(exe)
        .args(args)
        .env("HOME", home)
        .current_dir("/")
        .stdin(Stdio::null())
        .spawn()
}

/// Makes the app without its program, the way to it from the launcher's home
/// folder and, the first time, the launcher's preferences.
fn prepare(launcher: &Path, folder: &Path, user_home: &Path) -> Result<()> {
    let program = folder.join(GAME_APP).join("Contents/MacOS");
    let jagex = folder.join(HOME).join("Jagex");
    super::create_private_dir(folder)?;
    std::fs::create_dir_all(&program)?;
    std::fs::create_dir_all(&jagex)?;
    let app = folder.join(GAME_APP);
    let mut is_changed = replace_if_other(&app.join("Contents/Info.plist"), INFO.as_bytes())?;
    // The game shows an icon itself, but a Dock that restarts asks the app.
    if let Ok(icon) = std::fs::read(launcher.join(ICON)) {
        std::fs::create_dir_all(app.join("Contents/Resources"))?;
        is_changed |= replace_if_other(&app.join(ICON), &icon)?;
    }
    if is_changed {
        // Else macOS may go on with what it remembers of the app.
        File::open(&app)?.set_modified(SystemTime::now())?;
    }
    let link = jagex.join("launcher");
    let to = Path::new("../..").join(GAME_APP).join("Contents/MacOS");
    if std::fs::read_link(&link).ok().as_ref() != Some(&to) {
        crate::files::remove(&link)?;
        std::os::unix::fs::symlink(to, &link)?;
    }
    let preferences = program.join("preferences.cfg");
    if !preferences.exists() {
        let text = preferences_from(user_home);
        crate::files::replace(&preferences, text.as_bytes())?;
    }
    Ok(())
}

/// Whether it was replaced.
fn replace_if_other(path: &Path, content: &[u8]) -> Result<bool> {
    let is_other = std::fs::read(path).ok().as_deref() != Some(content);
    if is_other {
        crate::files::replace(path, content)?;
    }
    Ok(is_other)
}

/// The choices that the user made in the launcher, with the data of the game
/// where it always is: it is several GB, and the same for all characters.
fn preferences_from(user_home: &Path) -> String {
    let data = user_home.join("Jagex");
    let own = std::fs::read_to_string(data.join("launcher/preferences.cfg"));
    let own = own.unwrap_or_else(|_| "Language=0\n".into());
    let folders = ["cache_folder=", "user_folder="];
    let mut text: String = folders
        .map(|name| format!("{name}{}\n", data.display()))
        .concat();
    for line in own.lines() {
        if !folders.iter().any(|name| line.starts_with(name)) {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// `None` when this character's game is already open or on its way.
fn only_one(folder: &Path) -> Result<Option<File>> {
    let lock = File::create(folder.join(HOME).join("lock"))?;
    let app = folder.join(GAME_APP);
    let mut waited = Duration::ZERO;
    loop {
        let is_first = flock(&lock, FlockOperation::NonBlockingLockExclusive).is_ok();
        // The game outlives a helper that was ended.
        let games = programs_in(&app);
        let is_open = games.is_none_or(|games| games.into_iter().any(|pid| !is_stopped(pid)));
        if is_open || waited >= CLOSING {
            return Ok(None);
        }
        if is_first {
            break;
        }
        std::thread::sleep(LOOK);
        waited += LOOK;
    }
    // A held game whose helper was ended. Nobody else lets it go on.
    for pid in programs_in(&app).unwrap_or_default() {
        if is_stopped(pid)
            && let Some(pid) = Pid::from_raw(pid)
        {
            let _ = kill_process(pid, Signal::KILL);
        }
    }
    while is_in_use(&app) && waited < CLOSING {
        std::thread::sleep(LOOK);
        waited += LOOK;
    }
    Ok(Some(lock))
}

/// The game that the launcher starts, and its arguments. There is no limit:
/// the launcher first downloads it. `None` when the launcher ends without one.
fn wait_for_game(launcher: &mut Child, file: &Path) -> Result<Option<(Held, Vec<OsString>)>> {
    while launcher.try_wait()?.is_none() {
        for pid in children(launcher) {
            if let Some(args) = arguments_of(pid, file)
                && let Some(started) = started(pid)
                && let Some(pid) = Pid::from_raw(pid)
            {
                return Ok(Some((Held { pid, started }, args)));
            }
        }
        std::thread::sleep(LOOK);
    }
    Ok(None)
}

/// The game as the launcher started it.
struct Held {
    pid: Pid,
    started: (u64, u64),
}

impl Held {
    /// Also when the launcher is gone already.
    fn end(&self) {
        if started(self.pid.as_raw_nonzero().get()) == Some(self.started) {
            let _ = kill_process(self.pid, Signal::KILL);
        }
    }
}

fn end(launcher: &mut Child) -> Result<()> {
    let mut waited = Duration::ZERO;
    while launcher.try_wait()?.is_none() {
        if waited >= LAUNCHER_ENDS {
            kill_process(Pid::from_child(launcher), Signal::TERM)?;
            return launcher.wait().map(drop);
        }
        std::thread::sleep(LOOK);
        waited += LOOK;
    }
    Ok(())
}

unsafe extern "C" {
    fn proc_listchildpids(parent: c_int, buffer: *mut c_void, size: c_int) -> c_int;
    fn sysctl(
        name: *const c_int,
        name_length: c_uint,
        old: *mut c_void,
        old_size: *mut usize,
        new: *const c_void,
        new_size: usize,
    ) -> c_int;
}

fn children(parent: &Child) -> Vec<c_int> {
    let mut pids: [c_int; 64] = [0; 64];
    // SAFETY: the buffer is as large as the size says.
    let count = unsafe {
        proc_listchildpids(
            parent.id() as c_int,
            pids.as_mut_ptr().cast(),
            size_of_val(&pids) as c_int,
        )
    };
    let count = usize::try_from(count).unwrap_or(0).min(pids.len());
    pids[..count].to_vec()
}

/// The arguments of a running program, only when it runs from `file`. They may
/// hold something of the login, so they are never logged.
fn arguments_of(pid: c_int, file: &Path) -> Option<Vec<OsString>> {
    const CTL_KERN: c_int = 1;
    const KERN_PROCARGS2: c_int = 49;
    if program_of(pid)? != file {
        return None;
    }
    let name = [CTL_KERN, KERN_PROCARGS2, pid];
    // KERN_ARGMAX
    let mut size = 1 << 20;
    let mut buffer = zeroize::Zeroizing::new(vec![0u8; size]);
    // SAFETY: both buffers are as large as the sizes say.
    let failed = unsafe {
        sysctl(
            name.as_ptr(),
            name.len() as c_uint,
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null(),
            0,
        )
    };
    if failed != 0 {
        return None;
    }
    parse_arguments(buffer.get(..size)?)
}

/// How many there are, the path of the program, zeros, and then each argument
/// with a zero behind it. The environment follows. The first argument is the
/// name of the program.
fn parse_arguments(raw: &[u8]) -> Option<Vec<OsString>> {
    let (count, rest) = raw.split_first_chunk()?;
    let count = usize::try_from(c_int::from_ne_bytes(*count)).ok()?;
    let rest = &rest[rest.iter().position(|b| *b == 0)?..];
    let rest = &rest[rest.iter().position(|b| *b != 0)?..];
    let mut all = rest.split(|b| *b == 0);
    let found: Vec<OsString> = all
        .by_ref()
        .take(count)
        .map(|arg| OsStr::from_bytes(arg).into())
        .collect();
    // Without what follows, the last one may have been cut off.
    all.next()?;
    (count > 0 && found.len() == count).then(|| found[1..].to_vec())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::thread::JoinHandle;
    use std::time::Instant;

    use super::*;
    use crate::clients::launch::tests::{env_of, id};

    /// Says where it is and what it got, and goes on until it is told to stop.
    /// It waits a moment first: the one that is held never comes to that.
    const GAME: &str = r#"
        /bin/sleep 0.6
        { echo "$$"; echo "$HOME"; for a in "$@"; do echo "<$a>"; done; } > "$HOME/said.new"
        /bin/mv "$HOME/said.new" "$HOME/said"
        until [ -e "$0" ]; do /bin/sleep 0.1; done
    "#;

    struct Setup {
        dir: tempfile::TempDir,
        home: PathBuf,
        folder: PathBuf,
        app: PathBuf,
    }

    impl Setup {
        /// Jagex's launcher: puts the game in its home folder, starts it, does
        /// `then`, and ends after the game.
        fn new(then: &str) -> Self {
            Self::starting("rs2client", then)
        }

        /// With another name for the game's file at its start.
        fn starting(name: &str, then: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = |name: &str| dir.path().join(name);
            let (home, folder) = (path("home é"), path("characters/1"));
            std::fs::create_dir_all(&home).unwrap();
            let game = path("downloaded");
            // Not a copy: codesign now and then fails on what belongs to the
            // system's own file ("Attribute not found").
            std::fs::write(&game, std::fs::read("/bin/bash").unwrap()).unwrap();
            let all = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&game, all).unwrap();
            let signed = Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(&game)
                .output()
                .unwrap();
            assert!(signed.status.success(), "{signed:?}");
            let app = path("RuneScape.app");
            let exe = app.join(RS3_EXE);
            std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
            let script = format!(
                "#!/bin/bash\n\
                 echo \"$HOME $*\" >> '{started}'\n\
                 there=\"$HOME/Jagex/launcher\"\n\
                 mkdir -p \"$there\"; cp '{game}' \"$there/{name}\"\n\
                 \"$there/{name}\" -c '{GAME}' '{stop}' --size '' launcher 77 &\n\
                 {then}\n\
                 wait\n\
                 echo ended >> '{started}'\n",
                stop = path("stop").display(),
                started = path("launcher").display(),
                game = game.display(),
            );
            std::fs::write(&exe, script).unwrap();
            let all = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&exe, all).unwrap();
            Self {
                dir,
                home,
                folder,
                app,
            }
        }

        fn run(&self) -> JoinHandle<()> {
            let (app, folder, home) = (self.app.clone(), self.folder.clone(), self.home.clone());
            std::thread::spawn(move || run(&app, &folder, &home, &["--configURI".into()]).unwrap())
        }

        fn launcher(&self) -> String {
            std::fs::read_to_string(self.dir.path().join("launcher")).unwrap_or_default()
        }

        fn stop(&self) {
            std::fs::write(self.dir.path().join("stop"), "").unwrap();
        }

        fn has_game(&self) -> bool {
            is_in_use(&self.folder.join(GAME_APP))
        }
    }

    /// So nothing stays behind when a test fails.
    impl Drop for Setup {
        fn drop(&mut self) {
            // The file that tells them to stop goes away with the folder.
            kill_all(self.dir.path());
        }
    }

    fn until(what: &str, is_so: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !is_so() {
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The program that wrote this, and the rest of what it said.
    fn said(home: &Path) -> (PathBuf, String) {
        let file = home.join("said");
        until("the game says something", || file.exists());
        let text = std::fs::read_to_string(file).unwrap();
        let (pid, rest) = text.split_once('\n').unwrap();
        (program_of(pid.parse().unwrap()).unwrap(), rest.into())
    }

    #[test]
    fn the_helper_gets_the_login_the_app_and_the_folder() {
        let (app, folder) = (Path::new("/g/RuneScape.app"), Path::new("/l/characters/1"));
        let cmd = command(Path::new("/us"), app, folder, &id(), World::Live);
        assert_eq!(cmd.get_program(), "/us");
        let args: Vec<_> = cmd.get_args().collect();
        let address = "https://www.runescape.com/k=5/l=0/jav_config.ws";
        let all = [
            "--rs3-game",
            "/g/RuneScape.app",
            "/l/characters/1",
            "--configURI",
            address,
        ];
        assert_eq!(args, all);
        let test = command(Path::new("/us"), app, folder, &id(), World::PluginTest);
        let address = "https://www.runescape.com/k=5/l=0/jav_config_beta.ws";
        assert_eq!(test.get_args().last(), Some(address.as_ref()));
        assert_eq!(env_of(&cmd, "HOME"), None);
        assert_eq!(env_of(&cmd, HOME_OVERRIDE), Some(None));
        assert_eq!(env_of(&cmd, "JX_SESSION_ID"), Some(Some("sess-123".into())));
        for other in [vec![], vec!["--updated"], vec!["--rs3-game", "/only"]] {
            let other: Vec<OsString> = other.into_iter().map(Into::into).collect();
            assert!(!run_helper(&other));
        }
    }

    const PREFERENCES: &str = "Contents/MacOS/preferences.cfg";

    #[test]
    fn the_preferences_are_copied_once_and_then_left_alone() {
        let s = Setup::new("");
        let own = s.home.join("Jagex/launcher/preferences.cfg");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(
            &own,
            "Language=3\ncache_folder=/old\nconfirm_quit=0\nuser_folder=/old\n",
        )
        .unwrap();
        prepare(&s.app, &s.folder, &s.home).unwrap();
        let file = s.folder.join(GAME_APP).join(PREFERENCES);
        let text = std::fs::read_to_string(&file).unwrap();
        let data = s.home.join("Jagex").display().to_string();
        let lines = [
            format!("cache_folder={data}"),
            format!("user_folder={data}"),
            "Language=3".into(),
            "confirm_quit=0".into(),
        ];
        assert_eq!(text.lines().collect::<Vec<_>>(), lines);
        // From now on the launcher writes it.
        std::fs::write(&file, "confirm_quit=1\n").unwrap();
        prepare(&s.app, &s.folder, &s.home).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "confirm_quit=1\n");
    }

    #[test]
    fn the_game_has_the_icon_of_its_launcher() {
        let s = Setup::new("");
        prepare(&s.app, &s.folder, &s.home).unwrap();
        let icon = s.folder.join(GAME_APP).join(ICON);
        assert!(!icon.exists(), "a launcher without one is fine");
        std::fs::create_dir_all(s.app.join("Contents/Resources")).unwrap();
        for text in ["one", "new"] {
            std::fs::write(s.app.join(ICON), text).unwrap();
            prepare(&s.app, &s.folder, &s.home).unwrap();
            assert_eq!(std::fs::read_to_string(&icon).unwrap(), text);
        }
        let named = format!("<string>{}</string>", ICON.rsplit('/').next().unwrap());
        assert!(INFO.contains(&named));
    }

    #[test]
    fn without_preferences_of_the_user_the_launcher_gets_the_folders() {
        let s = Setup::new("");
        prepare(&s.app, &s.folder, &s.home).unwrap();
        let file = s.folder.join(GAME_APP).join(PREFERENCES);
        let text = std::fs::read_to_string(file).unwrap();
        let data = s.home.join("Jagex").display().to_string();
        assert_eq!(
            text,
            format!("cache_folder={data}\nuser_folder={data}\nLanguage=0\n")
        );
    }

    #[test]
    fn the_game_runs_from_its_app_with_the_same_options() {
        let s = Setup::new("");
        let helper = s.run();
        let (program, rest) = said(&s.home);
        let folder = std::fs::canonicalize(&s.folder).unwrap();
        assert_eq!(program, folder.join(GAME_APP).join(GAME_EXE));
        let home = s.home.display();
        assert_eq!(rest, format!("{home}\n<--size>\n<>\n<launcher>\n<77>\n"));
        // The first one is held: it never got to saying anything.
        assert!(!s.folder.join(HOME).join("said").exists());
        let launcher = format!("{} --configURI\n", s.folder.join(HOME).display());
        assert_eq!(s.launcher(), launcher);
        s.stop();
        helper.join().unwrap();
    }

    #[test]
    fn everything_ends_with_the_game() {
        let s = Setup::new("");
        let helper = s.run();
        said(&s.home);
        assert!(s.has_game() && !helper.is_finished());
        assert!(super::super::has_rs3_open(&[]));
        s.stop();
        helper.join().unwrap();
        assert!(!s.has_game(), "the held one is gone too");
        assert!(s.launcher().ends_with("ended\n"), "by itself");
    }

    #[test]
    fn a_game_that_cannot_be_taken_over_goes_on_as_it_is() {
        // The same file can't be started a second time. It gets its name when
        // it runs already, so that the helper doesn't see it before that.
        let s = Setup::starting(
            "new",
            r#"until [[ "$(/bin/ps -o comm= -p $!)" == */new ]]; do /bin/sleep 0.05; done
            chmod 000 "$there/new"; mv "$there/new" "$there/rs2client""#,
        );
        let helper = s.run();
        let (_, rest) = said(&s.folder.join(HOME));
        assert!(rest.ends_with("<launcher>\n<77>\n"));
        assert!(!s.home.join("said").exists() && !helper.is_finished());
        s.stop();
        helper.join().unwrap();
        assert!(s.launcher().ends_with("ended\n"));
    }

    #[test]
    fn a_launcher_that_ends_without_a_game_ends_the_helper() {
        let s = Setup::new("");
        std::fs::write(s.app.join(RS3_EXE), "#!/bin/bash\nexit 0\n").unwrap();
        s.run().join().unwrap();
        assert!(!s.has_game());
    }

    #[test]
    fn a_launcher_that_fails_is_told_to_lodestone() {
        let s = Setup::new("");
        let run = || run(&s.app, &s.folder, &s.home, &[]);
        std::fs::write(s.app.join(RS3_EXE), "#!/bin/bash\nexit 7\n").unwrap();
        assert!(run().unwrap_err().to_string().ends_with(": 7"));
        // Also when no app can be made for the game.
        std::fs::remove_dir_all(&s.folder).unwrap();
        std::fs::write(&s.folder, "").unwrap();
        assert!(run().unwrap_err().to_string().ends_with(": 7"));
        std::fs::remove_file(s.app.join(RS3_EXE)).unwrap();
        assert!(run().is_err());
    }

    /// Not a test by itself: a program that starts the helper, or the helper.
    /// Without what the next test sets, it does nothing.
    #[test]
    fn in_a_program_of_its_own() {
        let Some(dir) = std::env::var_os("LODESTONE_TEST_RS3").map(PathBuf::from) else {
            return;
        };
        let (folder, home) = (dir.join("characters/1"), dir.join("home é"));
        if std::env::var_os("LODESTONE_TEST_RS3_HELPER").is_some() {
            run(&dir.join("RuneScape.app"), &folder, &home, &[]).unwrap();
        } else {
            let mut helper = this_program(&dir);
            helper.env("LODESTONE_TEST_RS3_HELPER", "1");
            crate::clients::launch::spawn_detached(helper).unwrap();
            said(&home);
        }
    }

    fn this_program(dir: &Path) -> Command {
        let mut program = Command::new(std::env::current_exe().unwrap());
        let name = "platform::macos::rs3_game::tests::in_a_program_of_its_own";
        program
            .args(["--exact", name])
            .env("LODESTONE_TEST_RS3", dir);
        program
    }

    #[test]
    fn the_game_goes_on_when_lodestone_closes() {
        let s = Setup::new("");
        let lodestone = this_program(s.dir.path()).output().unwrap();
        assert!(lodestone.status.success(), "{lodestone:?}");
        std::thread::sleep(Duration::from_millis(500));
        assert!(s.has_game());
        s.stop();
        until("everything ends", || {
            !s.has_game() && s.launcher().ends_with("ended\n")
        });
    }

    #[test]
    fn a_stopped_game_takes_its_held_launcher_along() {
        let s = Setup::new("");
        let mut helper = this_program(s.dir.path());
        helper.env("LODESTONE_TEST_RS3_HELPER", "1");
        let game = crate::clients::launch::spawn_detached(helper).unwrap();
        said(&s.home);
        game.stop.stop();
        let ended = game.wait(|| {});
        assert!(ended.stopped);
        let how = ended.failure.map_or(String::new(), |f| f.status);
        assert!(!how.contains("signal"), "the helper was ended: {how}");
        until("everything ends", || {
            programs_in(s.dir.path()).unwrap().is_empty()
        });
        // It has cleared up too.
        assert!(!s.has_game());
    }

    fn kill_all(folder: &Path) {
        for pid in programs_in(folder).unwrap_or_default() {
            let _ = kill_process(Pid::from_raw(pid).unwrap(), Signal::KILL);
        }
    }

    #[test]
    fn the_held_game_ends_also_without_its_launcher() {
        let s = Setup::new("echo $$ > \"$HOME/pid\"");
        let helper = s.run();
        said(&s.home);
        let pid = std::fs::read_to_string(s.folder.join(HOME).join("pid")).unwrap();
        let launcher = Pid::from_raw(pid.trim().parse().unwrap()).unwrap();
        kill_process(launcher, Signal::KILL).unwrap();
        s.stop();
        helper.join().unwrap();
        // What was ended is gone a moment later.
        let end = Instant::now() + Duration::from_secs(5);
        while s.has_game() && Instant::now() < end {
            std::thread::sleep(LOOK);
        }
        let left = s.has_game();
        kill_all(&s.folder.join(GAME_APP));
        assert!(!left);
    }

    #[test]
    fn a_held_game_that_was_left_behind_is_cleared() {
        let s = Setup::new("");
        prepare(&s.app, &s.folder, &s.home).unwrap();
        let file = s.folder.join(GAME_APP).join(GAME_EXE);
        std::fs::copy(s.dir.path().join("downloaded"), &file).unwrap();
        let mut left = Command::new(&file)
            .args(["-c", "read"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        kill_process(Pid::from_child(&left), Signal::STOP).unwrap();
        until("it is held", || is_stopped(left.id() as i32));
        // One that still runs is somebody's game.
        let mut open = Command::new(&file)
            .args(["-c", "read"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        assert!(only_one(&s.folder).unwrap().is_none());
        assert!(left.try_wait().unwrap().is_none());
        open.kill().unwrap();
        open.wait().unwrap();
        let lock = only_one(&s.folder).unwrap();
        // What was ended is gone a moment later.
        let end = Instant::now() + Duration::from_secs(5);
        while left.try_wait().unwrap().is_none() && Instant::now() < end {
            std::thread::sleep(LOOK);
        }
        let ended = left.try_wait().unwrap().is_some();
        let _ = left.kill();
        assert!(lock.is_some(), "a new one may start");
        assert!(ended, "the held one has ended");
    }

    #[test]
    fn a_start_right_after_closing_waits_for_the_first_one_to_end() {
        let s = Setup::new("");
        prepare(&s.app, &s.folder, &s.home).unwrap();
        let first = only_one(&s.folder).unwrap();
        assert!(first.is_some());
        let folder = s.folder.clone();
        let second = std::thread::spawn(move || only_one(&folder).unwrap());
        std::thread::sleep(Duration::from_millis(300));
        assert!(!second.is_finished());
        drop(first);
        assert!(second.join().unwrap().is_some());
    }

    #[test]
    fn a_second_game_of_a_character_starts_as_before() {
        let s = Setup::new("");
        let first = s.run();
        // Also while the first one is still downloading.
        until("the first one starts", || !s.launcher().is_empty());
        let second = s.run();
        said(&s.home);
        until("the second one starts", || {
            s.launcher().lines().count() == 2
        });
        let homes = s.launcher();
        let homes: Vec<_> = homes.lines().collect();
        assert_eq!(homes[1], format!("{} --configURI", s.home.display()));
        s.stop();
        first.join().unwrap();
        second.join().unwrap();
    }
}
