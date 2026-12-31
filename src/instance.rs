//! One Lodestone at a time. Two would overwrite each other's settings, and
//! renewing the same login twice at once can sign the account out.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::platform;

/// Keeps other copies out for as long as it exists. The system lets go of it
/// when Lodestone ends, also after a crash.
pub struct Instance(#[allow(dead_code)] Option<File>);

/// `None` when another Lodestone is running. A folder that can't be written
/// to doesn't stop the start: the window then shows what is wrong.
pub fn claim(dir: &Path) -> Option<Instance> {
    let open = || {
        platform::create_private_dir(dir)?;
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("lock"))
    };
    let Ok(file) = open() else {
        return Some(Instance(None));
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => None,
        _ => Some(Instance(Some(file))),
    }
}

/// Waits for another Lodestone that is ending.
pub fn claim_within(dir: &Path, at_most: Duration) -> Option<Instance> {
    let end = Instant::now() + at_most;
    loop {
        let claimed = claim(dir);
        if claimed.is_some() || Instant::now() >= end {
            return claimed;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("new");
        let first = claim(&home).unwrap();
        assert!(claim(&home).is_none());
        drop(first);
        // A program that another test starts just now can hold it for a moment.
        assert!(claim_within(&home, Duration::from_secs(5)).is_some());
    }

    #[test]
    fn an_unusable_folder_does_not_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(claim(&file).is_some());
    }
}
