//! One RuneLite at a time. Its launcher gets RuneLite itself into a folder that
//! all accounts share, and empties each file before it writes it: two of them
//! at once spoil each other's files, and then RuneLite doesn't open.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use crate::clients::Step;

/// Where the launcher puts those files.
const FILES: &str = ".runelite/repository2";
/// A launcher can also stay as long as the game, such as with the launch mode
/// REFLECT. Then it is done when it wrote something, and nothing more for this
/// long.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// Or when it wrote nothing at all: there was nothing new, or it is slow.
const BEGINS_WITHIN: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 30 });
/// For a slow connection. After this, the next one starts anyway.
const WAIT_AT_MOST: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 120 });
const LOOK: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Turns(Mutex<Option<Last>>);

struct Last {
    started: Instant,
    launcher: Receiver<()>,
    folder: PathBuf,
    before: Files,
}

/// Over when it is dropped.
pub struct Turn {
    _ended: Sender<()>,
}

impl Turns {
    /// Waits for the launcher that was started before.
    pub fn wait(&self, tell: &dyn Fn(Step)) {
        if let Some(last) = self.last().as_ref() {
            last.wait(tell);
        }
    }

    /// Call when the launcher starts, and keep what this returns until it ends.
    pub fn begin(&self, home: &Path) -> Turn {
        let (turn, launcher) = channel();
        let folder = home.join(FILES);
        *self.last() = Some(Last {
            started: Instant::now(),
            launcher,
            before: files(&folder),
            folder,
        });
        Turn { _ended: turn }
    }

    fn last(&self) -> MutexGuard<'_, Option<Last>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Last {
    fn wait(&self, tell: &dyn Fn(Step)) {
        let has_ended =
            |within| self.launcher.recv_timeout(within) != Err(RecvTimeoutError::Timeout);
        if has_ended(Duration::ZERO) || self.started.elapsed() >= WAIT_AT_MOST {
            return;
        }
        tell(Step::Waiting("Waiting until the other RuneLite is ready…"));
        let (mut now, mut quiet_since) = (files(&self.folder), Instant::now());
        while !has_ended(LOOK) && self.started.elapsed() < WAIT_AT_MOST {
            let next = files(&self.folder);
            if next != now {
                (now, quiet_since) = (next, Instant::now());
            }
            let has_begun = now != self.before || self.started.elapsed() >= BEGINS_WITHIN;
            if has_begun && quiet_since.elapsed() >= QUIET {
                return;
            }
        }
    }
}

type Files = BTreeMap<OsString, (u64, Option<SystemTime>)>;

/// The size too: on Windows the time can stay the same until a file is closed.
fn files(folder: &Path) -> Files {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let known = files.filter_map(|file| {
        // Not `file.metadata()`, which Windows keeps in the folder's list.
        let about = std::fs::metadata(file.path()).ok()?;
        Some((file.file_name(), (about.len(), about.modified().ok())))
    });
    known.collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    /// How long the next one waits, and whether the user hears so.
    fn wait(turns: &Turns) -> (Duration, bool) {
        let (begun, told) = (Instant::now(), std::cell::Cell::new(false));
        turns.wait(&|step| told.set(matches!(step, Step::Waiting(_))));
        (begun.elapsed(), told.get())
    }

    #[test]
    fn a_launcher_waits_until_the_one_before_it_ended() {
        let home = tempfile::tempdir().unwrap();
        let turns = Turns::default();
        assert!(!wait(&turns).1);
        let first = turns.begin(home.path());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(first);
        });
        let (waited, told) = wait(&turns);
        assert!(waited >= Duration::from_millis(400) && waited < WAIT_AT_MOST);
        assert!(told);
        drop(turns.begin(home.path()));
        assert!(!wait(&turns).1);
    }

    #[test]
    fn one_that_stays_is_done_when_it_writes_no_more() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(FILES);
        std::fs::create_dir_all(&folder).unwrap();
        // Of an older version.
        let client = folder.join("client.jar");
        std::fs::write(&client, "old").unwrap();
        let long_ago = SystemTime::now() - Duration::from_secs(1_000_000);
        let file = std::fs::File::options().write(true).open(&client).unwrap();
        file.set_modified(long_ago).unwrap();
        drop(file);
        let turns = Turns::default();
        let _first = turns.begin(home.path());
        let begun = Instant::now();
        let writes = std::thread::spawn(move || {
            // It begins later than that it would be quiet.
            std::thread::sleep(QUIET * 3 / 2);
            let mut file = std::fs::File::create(&client).unwrap();
            while begun.elapsed() < QUIET * 5 / 2 {
                std::thread::sleep(LOOK);
                file.write_all(b"more").unwrap();
                // As it can be on Windows.
                file.set_modified(long_ago).unwrap();
            }
        });
        let (waited, _) = wait(&turns);
        assert!(waited >= QUIET * 3, "{waited:?}");
        writes.join().unwrap();
    }

    #[test]
    fn one_that_stays_and_writes_nothing_doesnt_hold_the_next_for_long() {
        let home = tempfile::tempdir().unwrap();
        let turns = Turns::default();
        let _first = turns.begin(home.path());
        let (waited, _) = wait(&turns);
        assert!(waited >= BEGINS_WITHIN - LOOK, "{waited:?}");
        assert!(waited < WAIT_AT_MOST, "{waited:?}");
    }
}
