//! File operations that several parts need.

use std::fs::{self, File};
use std::io::{ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Replaces `path` in one step, so a crash or a full disk leaves either the
/// old or the new contents.
pub fn replace(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = unfinished(path);
    let written = (|| {
        let mut file = File::create(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        patiently(|| fs::rename(&tmp, path))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// What `replace` writes first. It can stay behind when the computer stops.
pub fn unfinished(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    name.into()
}

/// Removes a file, a link (not what it points to) or a whole folder, if it
/// is there.
pub fn remove(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Another program, such as a virus scanner, may hold a file for a moment.
/// What isn't there won't come by waiting.
pub fn patiently<T>(mut action: impl FnMut() -> Result<T>) -> Result<T> {
    for _ in 0..PATIENCE {
        match action() {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
    action()
}

const PATIENCE: usize = 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_held_for_a_moment_is_tried_again() {
        let tries = |fails: usize, kind: ErrorKind| {
            let mut count = 0;
            let result = patiently(|| {
                count += 1;
                if count > fails {
                    return Ok(());
                }
                Err(kind.into())
            });
            (result.is_ok(), count)
        };
        assert_eq!(tries(2, ErrorKind::PermissionDenied), (true, 3));
        let end = PATIENCE + 1;
        assert_eq!(tries(99, ErrorKind::PermissionDenied), (false, end));
        assert_eq!(tries(2, ErrorKind::NotFound), (false, 1));
    }

    #[test]
    fn replace_leaves_only_the_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        for text in ["one", "two"] {
            replace(&path, text.as_bytes()).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn replace_waits_for_a_program_that_holds_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        // A folder can't be replaced by a file, until it is gone.
        fs::create_dir(&path).unwrap();
        let held = path.clone();
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            fs::remove_dir(held).unwrap();
        });
        replace(&path, b"new").unwrap();
        other.join().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn failed_replace_keeps_what_was_there() {
        let dir = tempfile::tempdir().unwrap();
        // A folder can't be replaced by a file.
        let path = dir.path().join("a.json");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), "x").unwrap();
        assert!(replace(&path, b"new").is_err());
        assert!(path.join("inside").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        // It writes next to the old one first, never in it.
        let path = dir.path().join("b.json");
        fs::write(&path, "old").unwrap();
        fs::create_dir(unfinished(&path)).unwrap();
        assert!(replace(&path, b"new").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    }

    #[test]
    fn remove_takes_files_folders_and_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (file, folder) = (dir.path().join("f"), dir.path().join("d"));
        fs::write(&file, "x").unwrap();
        fs::create_dir_all(folder.join("deep")).unwrap();
        for path in [&file, &folder, &file] {
            remove(path).unwrap();
            assert!(!path.exists());
        }
    }
}
