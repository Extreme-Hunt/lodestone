//! One RuneLite at a time. Its launcher gets RuneLite itself into a folder that
//! all accounts share, and empties each file before it writes it: two of them
//! at once spoil each other's files, and then RuneLite doesn't open.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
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
const LOOK: Duration = Duration::from_millis(100);

/// Closed when the launcher that was started last is done with the files.
#[derive(Default)]
pub struct Turns(Mutex<Option<Receiver<()>>>);

/// Over when it is dropped.
pub struct Turn {
    _ended: Sender<()>,
}

impl Turns {
    /// Waits for the launcher that was started before.
    pub fn wait(&self, home: &Path, tell: &dyn Fn(Step)) {
        let text = "Waiting until the other RuneLite is ready…";
        let Some(busy) = &*self.last() else {
            // Maybe Lodestone itself just opened again, such as after an update.
            let folder = home.join(FILES);
            if is_new(&files(&folder)) {
                tell(Step::Waiting(text));
                let (_turn, never) = channel();
                watch(&never, &folder, &Files::new());
            }
            return;
        };
        if busy.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
            tell(Step::Waiting(text));
            let _ = busy.recv();
        }
    }

    /// Call when the launcher starts, and keep what this returns until it ends.
    pub fn begin(&self, home: &Path) -> Turn {
        let (turn, ended) = channel();
        let (busy, done) = channel();
        let folder = home.join(FILES);
        let before = files(&folder);
        std::thread::spawn(move || {
            watch(&ended, &folder, &before);
            drop(busy);
        });
        *self.last() = Some(done);
        Turn { _ended: turn }
    }

    fn last(&self) -> MutexGuard<'_, Option<Receiver<()>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Returns when the launcher has ended, or is done with the files. From the
/// start, as only what changes tells that it is still busy.
fn watch(ended: &Receiver<()>, folder: &Path, before: &Files) {
    let started = Instant::now();
    let (mut now, mut quiet_since) = (files(folder), started);
    while ended.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
        let next = files(folder);
        if next != now {
            (now, quiet_since) = (next, Instant::now());
        }
        let has_begun = now != *before || started.elapsed() >= BEGINS_WITHIN;
        if has_begun && quiet_since.elapsed() >= QUIET {
            return;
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

/// Whether something was written there just now.
fn is_new(files: &Files) -> bool {
    let mut written = files.values().filter_map(|(_, written)| written.as_ref());
    written.any(|at| at.elapsed().is_ok_and(|ago| ago < QUIET))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    /// How long the next one waits, and whether the user hears so.
    fn wait(turns: &Turns, home: &Path) -> (Duration, bool) {
        let (begun, told) = (Instant::now(), std::cell::Cell::new(false));
        turns.wait(home, &|step| told.set(matches!(step, Step::Waiting(_))));
        (begun.elapsed(), told.get())
    }

    #[test]
    fn a_launcher_waits_until_the_one_before_it_ended() {
        let home = tempfile::tempdir().unwrap();
        let turns = Turns::default();
        assert!(!wait(&turns, home.path()).1);
        let first = turns.begin(home.path());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(first);
        });
        let (waited, told) = wait(&turns, home.path());
        assert!(waited >= Duration::from_millis(400) && waited < BEGINS_WITHIN);
        assert!(told);
        drop(turns.begin(home.path()));
        assert!(!wait(&turns, home.path()).1);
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
        let (waited, _) = wait(&turns, home.path());
        assert!(waited >= QUIET * 3, "{waited:?}");
        writes.join().unwrap();
    }

    #[test]
    fn a_slow_download_is_waited_for_until_the_end() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(FILES);
        std::fs::create_dir_all(&folder).unwrap();
        let turns = Turns::default();
        let _first = turns.begin(home.path());
        let begun = Instant::now();
        let takes = BEGINS_WITHIN * 3;
        let writes = std::thread::spawn(move || {
            let mut file = std::fs::File::create(folder.join("client.jar")).unwrap();
            while begun.elapsed() < takes {
                file.write_all(b"more").unwrap();
                std::thread::sleep(LOOK);
            }
        });
        wait(&turns, home.path());
        assert!(begun.elapsed() >= takes, "{:?}", begun.elapsed());
        writes.join().unwrap();
    }

    #[test]
    fn one_of_an_earlier_lodestone_is_waited_for_too() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(FILES);
        std::fs::create_dir_all(&folder).unwrap();
        let client = folder.join("client.jar");
        std::fs::write(&client, "new").unwrap();
        let begun = Instant::now();
        assert!(wait(&Turns::default(), home.path()).1);
        assert!(begun.elapsed() >= QUIET - LOOK, "{:?}", begun.elapsed());
        // Nothing was written lately, or the clock was set back.
        for written in [
            SystemTime::now() - QUIET * 2,
            SystemTime::now() + QUIET * 100,
        ] {
            let file = std::fs::File::options().write(true).open(&client).unwrap();
            file.set_modified(written).unwrap();
            drop(file);
            assert!(!wait(&Turns::default(), home.path()).1);
        }
    }

    #[test]
    fn one_that_was_ready_long_ago_holds_nobody() {
        let home = tempfile::tempdir().unwrap();
        let turns = Turns::default();
        let _first = turns.begin(home.path());
        std::thread::sleep(BEGINS_WITHIN + QUIET / 2);
        let (waited, told) = wait(&turns, home.path());
        assert!(waited < QUIET / 2 && !told, "{waited:?}");
    }

    #[test]
    fn one_that_stays_and_writes_nothing_doesnt_hold_the_next_for_long() {
        let home = tempfile::tempdir().unwrap();
        let turns = Turns::default();
        let _first = turns.begin(home.path());
        let (waited, _) = wait(&turns, home.path());
        assert!(waited >= BEGINS_WITHIN - LOOK, "{waited:?}");
        assert!(waited < BEGINS_WITHIN * 2, "{waited:?}");
    }
}
