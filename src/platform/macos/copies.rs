//! A copy of a game client for each character.
//!
//! When the Dock restarts, it shows one icon for all programs that run from the
//! same app. It goes by the place of the app, so every character gets a copy in
//! a folder of its own. The copies aren't changed, not even their name: then
//! their signature stays right, and RuneLite's own updater keeps working.

use std::ffi::{OsStr, OsString, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;

use super::disk::run;
use crate::clients::download::sha256_hex;
use crate::clients::launch::LaunchError;
use crate::files::remove;
use crate::log;
use crate::verify::VerifyError;

/// A client that is started from copies.
pub struct App<'a> {
    pub name: &'static str,
    /// Of a copy, before every start.
    pub check: &'a (dyn Fn(&Path) -> Result<(), VerifyError> + Sync),
    /// Of a copy and the original.
    pub is_outdated: &'a (dyn Fn(&Path, &Path) -> bool + Sync),
}

/// Jagex's ids are numbers. Anything else is hashed, so that nothing
/// unexpected becomes a path.
pub fn folder_name(character_id: &str) -> String {
    if is_plain(character_id) {
        character_id.into()
    } else {
        sha256_hex(character_id.as_bytes())
    }
}

fn is_plain(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The checked copy in `folder`, made or made again where needed. One that is
/// in use is never touched.
pub fn ready(app: &App, original: &Path, folder: &Path) -> Result<PathBuf, LaunchError> {
    let copy = folder.join(app.name);
    if !copy.exists() {
        make(app, original, folder)?;
    } else if is_in_use(&copy) {
        return match (app.check)(&copy) {
            Ok(()) => Ok(copy),
            Err(_) => Err(LaunchError::CopyInUse(app.name)),
        };
    } else {
        let is_good = (app.check)(&copy).is_ok();
        if !is_good || (app.is_outdated)(&copy, original) {
            match make(app, original, folder) {
                // Such as on a full disk. The older version works too.
                Err(e) if is_good => log::note("updating a copy of a game", &e),
                made => made?,
            }
        }
    }
    (app.check)(&copy)?;
    Ok(copy)
}

/// Made complete next to the old one, and then they change places in one step.
fn make(app: &App, original: &Path, folder: &Path) -> Result<(), LaunchError> {
    let (copy, new) = (
        folder.join(app.name),
        folder.join(format!(".new-{}", app.name)),
    );
    let made = (|| {
        std::fs::create_dir_all(folder)?;
        remove(&new)?;
        // A clone where the disk can do that, which takes no space.
        run(Command::new("/bin/cp").arg("-Rcp").args([original, &new]))?;
        put_in_place(&new, &copy)
    })();
    // The old one, or a new one that isn't complete.
    let _ = remove(&new);
    made.map_err(LaunchError::Copy)
}

/// Afterwards the old one, if there was one, is at `new`.
pub fn put_in_place(new: &Path, at: &Path) -> std::io::Result<()> {
    let how = if at.exists() {
        RenameFlags::EXCHANGE
    } else {
        RenameFlags::NOREPLACE
    };
    match renameat_with(CWD, new, CWD, at, how) {
        Err(Errno::NOTSUP | Errno::INVAL) => put_in_place_by_steps(new, at),
        done => Ok(done?),
    }
}

/// For disks that can't exchange, such as those of another kind than macOS's
/// own.
fn put_in_place_by_steps(new: &Path, at: &Path) -> std::io::Result<()> {
    let mut old = OsString::from(".old-");
    old.push(at.file_name().unwrap_or_default());
    let old = at.with_file_name(old);
    // From a time when this was interrupted.
    remove(&old)?;
    if !at.exists() {
        return std::fs::rename(new, at);
    }
    std::fs::rename(at, &old)?;
    if let Err(e) = std::fs::rename(new, at) {
        std::fs::rename(&old, at)?;
        return Err(e);
    }
    std::fs::rename(&old, new)
}

/// Removes the copies of characters that aren't in `keep`, except those in use.
pub fn keep_only(characters: &Path, keep: &[String]) {
    let keep: Vec<_> = keep.iter().map(|id| folder_name(id)).collect();
    let Ok(folders) = std::fs::read_dir(characters) else {
        return;
    };
    for folder in folders.flatten() {
        let name = folder.file_name().to_string_lossy().into_owned();
        let is_hash = name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let is_ours = is_plain(&name) || is_hash;
        if is_ours
            && !keep.contains(&name)
            && !is_in_use(&folder.path())
            && let Err(e) = remove(&folder.path())
        {
            log::note("removing the copies of a character", &e);
        }
    }
}

/// `CFBundleShortVersionString`. Not asked from macOS's own bundle functions:
/// those remember what was at a path before it was replaced.
pub fn version(app: &Path) -> Option<Vec<u64>> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8(output.stdout).ok()?;
    text.trim().split('.').map(|n| n.parse().ok()).collect()
}

/// Also the same version for the other processor, after someone moved to a new
/// Mac. A copy that updated itself is newer and stays.
pub fn older_build(copy: &Path, original: &Path, exe: &str) -> bool {
    match (version(copy), version(original)) {
        (Some(ours), Some(newest)) if ours == newest => other_program(copy, original, exe),
        (Some(ours), Some(newest)) => ours < newest,
        _ => false,
    }
}

/// For apps without a useful version. The program holds the signature, which
/// covers all other files, so it differs in every release.
pub fn other_program(copy: &Path, original: &Path, exe: &str) -> bool {
    match (
        std::fs::read(copy.join(exe)),
        std::fs::read(original.join(exe)),
    ) {
        (Ok(copy), Ok(original)) => copy != original,
        _ => false,
    }
}

unsafe extern "C" {
    fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
}

/// Whether a program runs from inside `folder`. Without an answer nothing may
/// be replaced, so then it counts as one.
pub fn is_in_use(folder: &Path) -> bool {
    programs_in(folder).is_none_or(|programs| !programs.is_empty())
}

/// The programs that run from inside `folder`, or `None` when macOS doesn't
/// tell.
pub fn programs_in(folder: &Path) -> Option<Vec<c_int>> {
    // macOS gives paths without links.
    let Ok(folder) = std::fs::canonicalize(folder) else {
        return Some(vec![]);
    };
    let mut running = running();
    // At least this program runs.
    if running.is_empty() {
        return None;
    }
    running.retain(|pid| program_of(*pid).is_some_and(|program| program.starts_with(&folder)));
    Some(running)
}

/// Whether RuneScape runs, also when something else started it.
pub fn has_rs3_open(_files: &[PathBuf]) -> bool {
    runs("rs2client")
}

pub fn is_steam_open() -> bool {
    runs("steam_osx")
}

/// Also when macOS doesn't tell.
fn runs(name: &str) -> bool {
    let all = running();
    // At least this program runs.
    all.is_empty()
        || all
            .into_iter()
            .filter_map(program_of)
            .any(|program| program.file_name() == Some(OsStr::new(name)))
}

fn running() -> Vec<c_int> {
    // SAFETY: without a buffer it only counts.
    let count = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
    // Room for programs that start in between.
    let mut pids: Vec<c_int> = vec![0; usize::try_from(count).unwrap_or(0) + 64];
    let size = c_int::try_from(size_of_val(pids.as_slice())).unwrap_or(c_int::MAX);
    // SAFETY: the buffer is as large as `size` says.
    let filled = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(filled).unwrap_or(0));
    pids
}

/// Its real path.
pub fn program_of(pid: c_int) -> Option<PathBuf> {
    // PROC_PIDPATHINFO_MAXSIZE
    let mut path = [0u8; 4096];
    // SAFETY: the buffer is as large as the size says.
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let length = usize::try_from(length).ok().filter(|n| *n > 0)?;
    Some(OsStr::from_bytes(&path[..length]).into())
}

#[cfg(test)]
pub(super) mod tests {
    use std::ffi::OsStr;
    use std::os::unix::fs::MetadataExt;
    use std::process::{Child, Command};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::platform::macos::disk::run;
    use crate::verify::VerifyError;

    const TEST: App = App {
        name: "RuneLite.app",
        check: &signature,
        is_outdated: &|copy, original| older_build(copy, original, "Contents/MacOS/client"),
    };

    pub fn signature(app: &Path) -> Result<(), VerifyError> {
        run(Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(app))
        .map_err(|e| VerifyError::BadSignature {
            app: app.into(),
            detail: e.to_string(),
        })
    }

    /// A signed app of this version that runs as long as it is told to.
    fn client(at: &Path, version: &str) {
        let (program, resources) = (at.join("Contents/MacOS"), at.join("Contents/Resources"));
        std::fs::create_dir_all(&program).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleExecutable</key><string>client</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleIdentifier</key><string>local.lodestone.test</string></dict></plist>"#
        );
        std::fs::write(at.join("Contents/Info.plist"), info).unwrap();
        std::fs::write(resources.join("text"), version).unwrap();
        std::fs::copy("/bin/sleep", program.join("client")).unwrap();
        let mut sign = Command::new("/usr/bin/codesign");
        run(sign.args(["--force", "--sign", "-"]).arg(at)).unwrap();
    }

    /// A disk of another kind than macOS's own.
    struct Other(tempfile::TempDir);

    impl Other {
        fn new(kind: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let (file, at) = (dir.path().join("a.dmg"), dir.path().join("disk"));
            let mut create = Command::new("/usr/bin/hdiutil");
            run(create
                .args(["create", "-quiet", "-size", "8m", "-fs", kind])
                .arg(&file))
            .unwrap();
            let mut attach = Command::new("/usr/bin/hdiutil");
            attach.args(["attach", "-quiet", "-nobrowse", "-mountpoint"]);
            run(attach.arg(&at).arg(&file)).unwrap();
            Self(dir)
        }
    }

    impl Drop for Other {
        fn drop(&mut self) {
            let mut detach = Command::new("/usr/bin/hdiutil");
            let _ = run(detach
                .args(["detach", "-quiet", "-force"])
                .arg(self.0.path().join("disk")));
        }
    }

    #[test]
    fn a_program_is_found_whoever_started_it() {
        let ours = std::env::current_exe().unwrap();
        assert!(runs(ours.file_name().unwrap().to_str().unwrap()));
        assert!(!runs("a-program-that-nobody-has"));
    }

    #[test]
    fn a_copy_is_also_replaced_on_other_kinds_of_disks() {
        for kind in ["HFS+", "ExFAT"] {
            let disk = Other::new(kind);
            let at = disk.0.path().join("disk/a.app");
            let new = at.with_file_name(".new-a.app");
            for text in ["one", "two", "three"] {
                std::fs::create_dir(&new).unwrap();
                std::fs::write(new.join("text"), text).unwrap();
                put_in_place(&new, &at).unwrap_or_else(|e| panic!("{kind}: {e}"));
                assert_eq!(std::fs::read_to_string(at.join("text")).unwrap(), text);
                remove(&new).unwrap();
            }
            let left = std::fs::read_dir(at.parent().unwrap()).unwrap().flatten();
            let left: Vec<_> = left.map(|f| f.file_name().into_string().unwrap()).collect();
            assert!(!left.iter().any(|name| name.contains("-a.app")), "{left:?}");
        }
    }

    fn within(mut is_so: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !is_so() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    struct Open(Child);

    impl Open {
        fn start(app: &Path) -> Self {
            let mut command = Command::new(app.join("Contents/MacOS/client"));
            let open = Self(command.arg("60").spawn().unwrap());
            // On a busy computer macOS can still be checking the program.
            let pid = c_int::try_from(open.0.id()).unwrap();
            let app = std::fs::canonicalize(app).unwrap();
            within(|| program_of(pid).is_some_and(|program| program.starts_with(&app)));
            open
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Setup {
        dir: tempfile::TempDir,
        original: PathBuf,
    }

    impl Setup {
        fn new(version: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let original = dir.path().join("original/RuneLite.app");
            client(&original, version);
            Self { dir, original }
        }
        fn folder(&self, id: &str) -> PathBuf {
            self.dir.path().join("characters").join(folder_name(id))
        }
        fn ready(&self, id: &str) -> Result<PathBuf, LaunchError> {
            ready(&TEST, &self.original, &self.folder(id))
        }
        fn release(&self, version: &str) {
            std::fs::remove_dir_all(&self.original).unwrap();
            client(&self.original, version);
        }
    }

    fn says(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/text")).unwrap()
    }

    fn inode(app: &Path) -> u64 {
        std::fs::metadata(app).unwrap().ino()
    }

    fn names(folder: &Path) -> Vec<String> {
        let name = |e: std::io::Result<std::fs::DirEntry>| e.unwrap().file_name();
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|e| name(e).to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_ids_of_digits_are_used_as_they_are() {
        for id in ["1", "123456789", &"9".repeat(20)] {
            assert_eq!(folder_name(id), id);
        }
        let long = "9".repeat(21);
        for id in ["", "..", "a/b", "12a", " 12", long.as_str(), "１２"] {
            let name = folder_name(id);
            assert_eq!(name.len(), 64, "{id}");
            assert!(name.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
        }
        assert_ne!(folder_name("12a"), folder_name("12b"));
    }

    #[test]
    fn each_character_gets_its_own_copy_with_the_apps_name() {
        let s = Setup::new("2.8.1");
        let (one, two) = (s.ready("1").unwrap(), s.ready("2").unwrap());
        assert_ne!(one, two);
        for copy in [&one, &two] {
            assert_eq!(copy.file_name(), Some(OsStr::new("RuneLite.app")));
            assert_eq!(says(copy), "2.8.1");
            assert_ne!(inode(copy), inode(&s.original));
        }
        // It is only made once.
        let before = inode(&one);
        assert_eq!(inode(&s.ready("1").unwrap()), before);
        assert_eq!(names(&s.folder("1")), ["RuneLite.app"]);
    }

    #[test]
    fn a_changed_copy_is_made_again() {
        let s = Setup::new("2.8.1");
        let copy = s.ready("1").unwrap();
        let added = copy.join("Contents/Resources/added");
        std::fs::write(&added, "{}").unwrap();
        s.ready("1").unwrap();
        assert!(!added.exists());
        std::fs::write(copy.join("Contents/Resources/text"), "changed").unwrap();
        assert_eq!(says(&s.ready("1").unwrap()), "2.8.1");
        assert_eq!(names(&s.folder("1")), ["RuneLite.app"]);
    }

    #[test]
    fn an_outdated_copy_is_replaced_but_a_newer_one_stays() {
        let s = Setup::new("2.8.9");
        s.ready("1").unwrap();
        s.release("2.8.10");
        assert_eq!(says(&s.ready("1").unwrap()), "2.8.10");
        s.release("2.8.9");
        assert_eq!(says(&s.ready("1").unwrap()), "2.8.10");
    }

    #[test]
    fn a_copy_for_the_other_processor_is_replaced() {
        let s = Setup::new("2.8.1");
        s.ready("1").unwrap();
        let program = s.original.join("Contents/MacOS/client");
        std::fs::remove_file(&program).unwrap();
        std::fs::copy("/bin/cat", &program).unwrap();
        let mut sign = Command::new("/usr/bin/codesign");
        run(sign.args(["--force", "--sign", "-"]).arg(&s.original)).unwrap();
        let copy = s.ready("1").unwrap().join("Contents/MacOS/client");
        assert!(std::fs::read(copy).unwrap() == std::fs::read(program).unwrap());
    }

    #[test]
    fn another_release_of_the_old_school_client_replaces_the_copy() {
        let s = Setup::new("1");
        let app = App {
            is_outdated: &|copy, original| other_program(copy, original, "Contents/MacOS/client"),
            ..TEST
        };
        let go = || ready(&app, &s.original, &s.folder("1")).unwrap();
        let before = inode(&go());
        assert_eq!(inode(&go()), before);
        // Only the texts differ, but the signature in the program covers those.
        s.release("0.9");
        assert_eq!(says(&go()), "0.9");
    }

    #[test]
    fn a_copy_in_use_is_left_alone() {
        let s = Setup::new("2.8.0");
        let copy = s.ready("1").unwrap();
        let before = inode(&copy);
        let open = Open::start(&copy);
        s.release("2.8.1");
        assert_eq!(says(&s.ready("1").unwrap()), "2.8.0");
        assert_eq!(inode(&copy), before);
        drop(open);
        assert_eq!(says(&s.ready("1").unwrap()), "2.8.1");
    }

    #[test]
    fn a_changed_copy_in_use_is_refused() {
        let s = Setup::new("2.8.1");
        let copy = s.ready("1").unwrap();
        let _open = Open::start(&copy);
        let text = copy.join("Contents/Resources/text");
        // Just after the first start macOS can refuse it for a moment.
        within(|| std::fs::write(&text, "changed").is_ok());
        let refused = s.ready("1");
        assert!(matches!(
            refused,
            Err(LaunchError::CopyInUse("RuneLite.app"))
        ));
        assert_eq!(std::fs::read_to_string(text).unwrap(), "changed");
    }

    #[test]
    fn in_use_is_seen_through_a_link_and_with_spaces_and_accents() {
        let s = Setup::new("1");
        let real = s.dir.path().join("Other disk é");
        std::fs::create_dir(&real).unwrap();
        let link = s.dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let copy = ready(&TEST, &s.original, &link.join("1")).unwrap();
        assert!(!is_in_use(&copy));
        let _open = Open::start(&copy);
        assert!(is_in_use(&copy));
        assert!(is_in_use(&real.join("1/RuneLite.app")));
        assert!(!is_in_use(&s.original));
        assert!(!is_in_use(&s.dir.path().join("gone.app")));
        // Another app whose name only starts the same.
        assert!(!is_in_use(&real.join("1/RuneLite")));
    }

    #[test]
    fn a_leftover_of_an_interrupted_copy_is_no_problem() {
        let s = Setup::new("1");
        let half = s.folder("1").join(".new-RuneLite.app/Contents");
        std::fs::create_dir_all(&half).unwrap();
        std::fs::write(half.join("Info.plist"), "half").unwrap();
        assert_eq!(says(&s.ready("1").unwrap()), "1");
        assert_eq!(names(&s.folder("1")), ["RuneLite.app"]);
    }

    #[test]
    fn an_older_copy_starts_when_no_new_one_can_be_made() {
        let s = Setup::new("1");
        let copy = s.ready("1").unwrap();
        let always = App {
            is_outdated: &|_, _| true,
            ..TEST
        };
        std::fs::remove_dir_all(&s.original).unwrap();
        // The older one still starts.
        assert_eq!(ready(&always, &s.original, &s.folder("1")).unwrap(), copy);
        assert_eq!(says(&copy), "1");
        signature(&copy).unwrap();
        assert_eq!(names(&s.folder("1")), ["RuneLite.app"]);
        // But not when it is damaged.
        std::fs::write(copy.join("Contents/Resources/text"), "x").unwrap();
        let failed = ready(&always, &s.original, &s.folder("1"));
        assert!(matches!(failed, Err(LaunchError::Copy(_))));
    }

    #[test]
    fn a_copy_that_a_failed_update_damaged_does_not_start() {
        let s = Setup::new("1");
        s.ready("1").unwrap();
        let damages = App {
            is_outdated: &|copy, _| {
                std::fs::write(copy.join("Contents/Resources/text"), "x").unwrap();
                true
            },
            ..TEST
        };
        std::fs::remove_dir_all(&s.original).unwrap();
        let failed = ready(&damages, &s.original, &s.folder("1"));
        assert!(matches!(failed, Err(LaunchError::Verify(_))), "{failed:?}");
    }

    #[test]
    fn copies_of_characters_that_are_gone_are_removed_unless_in_use() {
        let s = Setup::new("1");
        for id in ["1", "2", "3", "odd"] {
            s.ready(id).unwrap();
        }
        let characters = s.dir.path().join("characters");
        std::fs::create_dir(characters.join("notes")).unwrap();
        let open = Open::start(&s.folder("2").join(TEST.name));
        keep_only(&characters, &["1".into()]);
        assert_eq!(names(&characters), ["1", "2", "notes"]);
        drop(open);
        keep_only(&characters, &["1".into()]);
        assert_eq!(names(&characters), ["1", "notes"]);
        // Nothing there yet.
        keep_only(&s.dir.path().join("none"), &[]);
    }
}
