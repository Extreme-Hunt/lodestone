//! Getting updates before the user presses Play, which must never be in the way
//! of what the user does.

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
    /// How many things the user waits for, and which client the last is about.
    waiting: usize,
    wanted: Option<Client>,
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
        let mut now = self.now();
        now.waiting += 1;
        now.wanted = wanted;
    }

    /// What the user waited for has begun.
    pub fn has_room(&self) {
        let mut now = self.now();
        now.waiting = now.waiting.saturating_sub(1);
    }

    pub fn is_awaited(&self) -> bool {
        self.now().waiting > 0
    }

    pub fn pause(&self, client: Client) {
        let mut now = self.now();
        now.is_paused |= now.busy == Some(client);
    }

    pub fn asked(&self) -> Option<Why> {
        let now = self.now();
        let busy = now.busy?;
        if now.waiting > 0 && now.wanted != Some(busy) {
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
        // Closing, while that is still to come.
        stopper.make_room(None);
        stopper.has_room();
        assert_eq!(stopper.asked(), Some(Why::MakeRoom));
        stopper.has_room();
        assert_eq!(stopper.asked(), None);
    }
}
