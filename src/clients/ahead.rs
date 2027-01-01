//! Getting updates before the user presses Play, which must never be in the way
//! of what the user does.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// Why to stop with what is downloaded ahead of time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// The user wants something else done.
    MakeRoom,
    Pause,
}

const BUSY: u8 = 1;
const MAKE_ROOM: u8 = 2;
const PAUSE: u8 = 3;

/// Lets the window stop it. Has no effect on other downloads.
#[derive(Debug, Clone, Default)]
pub struct Stopper(Arc<AtomicU8>);

impl Stopper {
    pub fn begin(&self) {
        self.0.store(BUSY, Ordering::Relaxed);
    }

    pub fn end(&self) {
        self.0.store(0, Ordering::Relaxed);
    }

    pub fn stop(&self, why: Why) {
        // Only while it is busy: what is asked too late is for nobody.
        let change = |from, to| {
            let order = Ordering::Relaxed;
            let _ = self.0.compare_exchange(from, to, order, order);
        };
        match why {
            Why::Pause => change(BUSY, PAUSE),
            Why::MakeRoom => {
                change(BUSY, MAKE_ROOM);
                change(PAUSE, MAKE_ROOM);
            }
        }
    }

    pub fn asked(&self) -> Option<Why> {
        match self.0.load(Ordering::Relaxed) {
            MAKE_ROOM => Some(Why::MakeRoom),
            PAUSE => Some(Why::Pause),
            _ => None,
        }
    }
}

/// How it goes with one client.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Checking,
    /// From 0 to 1.
    Downloading(f32),
    /// `new` when it was downloaded just now.
    Newest {
        new: bool,
    },
    Paused,
    /// Something else came first.
    Later,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_busy_can_be_stopped() {
        let stopper = Stopper::default();
        stopper.stop(Why::Pause);
        assert_eq!(stopper.asked(), None);
        stopper.begin();
        assert_eq!(stopper.asked(), None);
        stopper.stop(Why::Pause);
        assert_eq!(stopper.asked(), Some(Why::Pause));
        // Play right after Pause is more urgent, and not the other way around.
        stopper.stop(Why::MakeRoom);
        stopper.stop(Why::Pause);
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
        stopper.end();
        assert_eq!(stopper.asked(), None);
    }
}
