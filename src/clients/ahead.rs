//! Getting updates before the user presses Play, which must never be in the way
//! of what the user does.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::Client;

/// Why to stop with what is downloaded ahead of time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// The user wants something else done.
    MakeRoom,
    Pause,
}

/// Lets the window stop it. Has no effect on other downloads.
#[derive(Debug, Clone, Default)]
pub struct Stopper(Arc<Mutex<Now>>);

#[derive(Debug, Default)]
struct Now {
    /// What is looked for or downloaded ahead of time.
    busy: Option<Client>,
    is_paused: bool,
    /// What the user waits for, in order, and which client it is about.
    waiting: VecDeque<Option<Client>>,
    /// The user has just switched this off.
    is_off: bool,
    is_closing: bool,
}

impl Stopper {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn begin(&self, client: Client) {
        let mut now = self.now();
        (now.busy, now.is_paused) = (Some(client), false);
    }

    pub fn end(&self) {
        self.now().busy = None;
    }

    pub fn is_busy(&self) -> bool {
        self.now().busy.is_some()
    }

    /// The user waits for something from now on. What goes on for `wanted` is
    /// of use to them, and anything else is in the way.
    pub fn make_room(&self, wanted: Option<Client>) {
        self.now().waiting.push_back(wanted);
    }

    /// What the user waited for first has begun.
    pub fn has_room(&self) {
        self.now().waiting.pop_front();
    }

    /// Stops what nobody waits for, until the worker knows about it too.
    pub fn switch_off(&self, is_off: bool) {
        self.now().is_off = is_off;
    }

    pub fn close(&self) {
        self.now().is_closing = true;
    }

    /// Whether nothing may begin now.
    pub fn is_awaited(&self) -> bool {
        let now = self.now();
        !now.waiting.is_empty() || now.is_off || now.is_closing
    }

    pub fn pause(&self, client: Client) {
        let mut now = self.now();
        now.is_paused |= now.busy == Some(client);
    }

    pub fn asked(&self) -> Option<Why> {
        let now = self.now();
        let busy = now.busy?;
        let next = now.waiting.front();
        let is_wanted = next == Some(&Some(busy));
        if now.is_closing || !is_wanted && (next.is_some() || now.is_off) {
            return Some(Why::MakeRoom);
        }
        now.is_paused.then_some(Why::Pause)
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
    fn only_the_client_that_is_busy_can_be_paused() {
        let stopper = Stopper::default();
        stopper.pause(Client::RuneLite);
        stopper.begin(Client::RuneLite);
        assert_eq!(stopper.asked(), None);
        // The window hears a little later that it went on with the next one.
        stopper.pause(Client::RuneScape);
        assert_eq!(stopper.asked(), None);
        stopper.pause(Client::RuneLite);
        assert_eq!(stopper.asked(), Some(Why::Pause));
        // Play right after Pause is more urgent.
        stopper.make_room(None);
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
        stopper.end();
        assert_eq!(stopper.asked(), None);
    }

    #[test]
    fn everything_else_makes_room_until_the_user_has_what_they_wait_for() {
        let stopper = Stopper::default();
        // Also what only begins after that.
        stopper.make_room(Some(Client::RuneLite));
        stopper.begin(Client::RuneScape);
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
        stopper.begin(Client::RuneLite);
        assert_eq!(stopper.asked(), None);
        // That still comes first when there is more to do.
        stopper.make_room(None);
        stopper.switch_off(true);
        assert_eq!(stopper.asked(), None);
        stopper.has_room();
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
        stopper.has_room();
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
        stopper.switch_off(false);
        assert_eq!(stopper.asked(), None);
        assert!(!stopper.is_awaited());
        // Nobody waits for anything any more.
        stopper.make_room(Some(Client::RuneLite));
        stopper.close();
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
    }
}
