//! One RuneLite at a time. Its launcher gets RuneLite itself into a folder that
//! all accounts share, and empties each file before it writes it: two of them
//! at once spoil each other's files, and then RuneLite doesn't open.

use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use crate::clients::Step;

/// Where the launcher puts those files.
const FILES: &str = ".runelite/repository2";
/// A launcher can also stay as long as the game, such as with the launch mode
/// REFLECT. Then it is done when nothing was written for this long.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// For a slow connection. After this, the next one starts anyway.
const WAIT_AT_MOST: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 120 });
const LOOK: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Turns(Mutex<Option<Last>>);

struct Last {
    started: Instant,
    launcher: Receiver<()>,
}

/// Over when it is dropped.
pub struct Turn {
    _ended: Sender<()>,
}

impl Turns {
    /// Waits for the launcher that was started before. Keep what this returns
    /// until the new one ends.
    pub fn next(&self, home: &Path, tell: &dyn Fn(Step)) -> Turn {
        let mut last = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = last.as_ref() {
            last.wait(&home.join(FILES), tell);
        }
        let (turn, launcher) = channel();
        *last = Some(Last {
            started: Instant::now(),
            launcher,
        });
        Turn { _ended: turn }
    }
}

impl Last {
    fn wait(&self, files: &Path, tell: &dyn Fn(Step)) {
        let mut look = Duration::ZERO;
        while let Err(RecvTimeoutError::Timeout) = self.launcher.recv_timeout(look) {
            let since = self.started.elapsed();
            if since >= WAIT_AT_MOST || since >= QUIET && is_quiet(files) {
                return;
            }
            if look.is_zero() {
                tell(Step::Waiting("Waiting until the other RuneLite is ready…"));
            }
            look = LOOK;
        }
    }
}

/// Not when that can't be told.
fn is_quiet(files: &Path) -> bool {
    let files = std::fs::read_dir(files).into_iter().flatten().flatten();
    let written = files.filter_map(|file| file.metadata().ok()?.modified().ok());
    let newest = written.max().and_then(|at| at.elapsed().ok());
    newest.is_some_and(|ago| ago >= QUIET)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long the next one waits, and whether the user hears so.
    fn next(turns: &Turns, home: &Path) -> (Duration, bool, Turn) {
        let (begun, told) = (Instant::now(), std::cell::Cell::new(false));
        let turn = turns.next(home, &|step| {
            told.set(matches!(step, Step::Waiting(_)));
        });
        (begun.elapsed(), told.get(), turn)
    }

    #[test]
    fn a_launcher_waits_until_the_one_before_it_ended() {
        let home = tempfile::tempdir().unwrap();
        let turns = Turns::default();
        let (_, told, first) = next(&turns, home.path());
        assert!(!told);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(first);
        });
        let (waited, told, second) = next(&turns, home.path());
        assert!(waited >= Duration::from_millis(400) && waited < WAIT_AT_MOST);
        assert!(told);
        drop(second);
        let (_, told, _third) = next(&turns, home.path());
        assert!(!told);
    }

    #[test]
    fn one_that_stays_only_counts_while_it_writes() {
        let home = tempfile::tempdir().unwrap();
        let files = home.path().join(FILES);
        std::fs::create_dir_all(&files).unwrap();
        let client = files.join("client.jar");
        std::fs::write(&client, "").unwrap();
        let turns = Turns::default();
        let (_, _, _first) = next(&turns, home.path());
        let begun = Instant::now();
        let writes = std::thread::spawn(move || {
            while begun.elapsed() < QUIET * 3 / 2 {
                std::thread::sleep(LOOK);
                std::fs::write(&client, "more").unwrap();
            }
        });
        let (waited, _, _second) = next(&turns, home.path());
        assert!(waited >= QUIET * 2, "{waited:?}");
        writes.join().unwrap();

        // Nothing tells what this one does.
        let turns = Turns::default();
        let nothing = home.path().join("empty");
        let (_, _, _first) = next(&turns, &nothing);
        let (waited, _, _second) = next(&turns, &nothing);
        assert!(waited >= WAIT_AT_MOST - LOOK, "{waited:?}");
    }
}
