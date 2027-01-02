//! Presses on a controller, for the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, GamepadId, GilrsBuilder};

use crate::log;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Choose,
    Back,
    Stop,
    Settings,
}

pub trait Gamepad {
    /// Only while this is on, a press counts. Costs nothing until the first
    /// time.
    fn listen(&mut self, on: bool);
    fn pressed(&mut self) -> Option<Press>;
}

/// All controllers of this computer.
pub struct Gamepads<W> {
    /// Called after every press. Gone when the thread has it.
    wake: Option<W>,
    is_on: Arc<AtomicBool>,
    presses: Option<Receiver<Press>>,
}

impl<W: Fn() + Send + 'static> Gamepads<W> {
    pub fn new(wake: W) -> Self {
        Self {
            wake: Some(wake),
            is_on: Arc::default(),
            presses: None,
        }
    }
}

impl<W: Fn() + Send + 'static> Gamepad for Gamepads<W> {
    fn listen(&mut self, on: bool) {
        let was_on = self.is_on.swap(on, Ordering::Relaxed);
        if on && !was_on {
            // From before.
            while self.pressed().is_some() {}
        }
        if let Some(wake) = self.wake.take_if(|_| on) {
            let (sender, presses) = channel();
            self.presses = Some(presses);
            let is_on = self.is_on.clone();
            // Without it, Lodestone works as before.
            let _ = std::thread::Builder::new()
                .name("lodestone-gamepads".into())
                .spawn(move || follow(&sender, &is_on, wake));
        }
    }

    fn pressed(&mut self) -> Option<Press> {
        self.presses.as_ref()?.try_recv().ok()
    }
}

/// Until the window is gone.
fn follow(presses: &Sender<Press>, is_on: &AtomicBool, wake: impl Fn()) {
    let builder = GilrsBuilder::new().with_force_feedback(false);
    let mut all = match builder.build() {
        Ok(all) => all,
        Err(e) => return log::note("looking for controllers", &e),
    };
    let mut held = Held::default();
    loop {
        // Without a direction that repeats, this costs nothing.
        let wait = held
            .next
            .map(|next| next.saturating_duration_since(Instant::now()));
        let event = all.next_event_blocking(wait);
        let now = Instant::now();
        let press = match event {
            Some(event) => moved(event.event).and_then(|what| held.take(event.id, what, now)),
            None => held.again(now),
        };
        if !is_on.load(Ordering::Relaxed) {
            held.next = None;
            continue;
        }
        if let Some(press) = press {
            if presses.send(press).is_err() {
                return;
            }
            wake();
        }
    }
}

/// What happened on a controller.
enum Moved {
    Down(Button),
    Up(Button),
    Axis(Axis, f32),
    Gone,
}

fn moved(event: EventType) -> Option<Moved> {
    Some(match event {
        EventType::ButtonPressed(button, _) => Moved::Down(button),
        EventType::ButtonReleased(button, _) => Moved::Up(button),
        EventType::AxisChanged(axis, value, _) => Moved::Axis(axis, value),
        EventType::Disconnected => Moved::Gone,
        _ => return None,
    })
}

/// As the system does for the arrow keys.
const FIRST: Duration = Duration::from_millis(400);
const NEXT: Duration = Duration::from_millis(120);
/// How far the stick has to go, and how far back.
const FAR: f32 = 0.6;
const NEAR: f32 = 0.4;
/// Steam shows a controller a second time, as one of its own. Two thumbs are
/// never this close.
const SAME: Duration = Duration::from_millis(40);

/// What is held, and when it counts again.
struct Held<Id = GamepadId> {
    stick: (f32, f32),
    direction: Option<Press>,
    next: Option<Instant>,
    last: Option<(Id, Press, Instant)>,
}

impl<Id> Default for Held<Id> {
    fn default() -> Self {
        Self {
            stick: (0.0, 0.0),
            direction: None,
            next: None,
            last: None,
        }
    }
}

impl<Id: Copy + PartialEq> Held<Id> {
    fn take(&mut self, id: Id, what: Moved, now: Instant) -> Option<Press> {
        let press = match what {
            Moved::Down(button) => {
                let press = of(button)?;
                if is_direction(press) {
                    self.hold(press, now);
                }
                press
            }
            Moved::Up(button) => {
                if of(button).is_some_and(|press| self.direction == Some(press)) {
                    self.let_go();
                }
                return None;
            }
            Moved::Axis(axis, value) => {
                match axis {
                    Axis::LeftStickX => self.stick.0 = value,
                    Axis::LeftStickY => self.stick.1 = value,
                    _ => return None,
                }
                self.tilt(now)?
            }
            Moved::Gone => {
                self.stick = (0.0, 0.0);
                self.let_go();
                return None;
            }
        };
        let again = self.last.replace((id, press, now));
        let is_same = again.is_some_and(|(other, before, at)| {
            other != id && before == press && now.saturating_duration_since(at) < SAME
        });
        (!is_same).then_some(press)
    }

    fn tilt(&mut self, now: Instant) -> Option<Press> {
        let (x, y) = self.stick;
        let far = x.abs().max(y.abs());
        if far < NEAR {
            self.let_go();
            return None;
        }
        let towards = match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
            (true, true, _) => Press::Right,
            (true, false, _) => Press::Left,
            (false, _, true) => Press::Up,
            (false, _, false) => Press::Down,
        };
        // Around a corner it is a new direction only when it is far again.
        if far < FAR || self.direction == Some(towards) {
            return None;
        }
        self.hold(towards, now);
        Some(towards)
    }

    fn hold(&mut self, direction: Press, now: Instant) {
        self.direction = Some(direction);
        self.next = Some(now + FIRST);
    }

    fn let_go(&mut self) {
        self.direction = None;
        self.next = None;
    }

    /// For a direction that is still held.
    fn again(&mut self, now: Instant) -> Option<Press> {
        if self.next? > now {
            return None;
        }
        self.next = Some(now + NEXT);
        self.direction
    }
}

fn is_direction(press: Press) -> bool {
    matches!(press, Press::Up | Press::Down | Press::Left | Press::Right)
}

/// By place, as on an Xbox controller.
fn of(button: Button) -> Option<Press> {
    Some(match button {
        Button::DPadUp => Press::Up,
        Button::DPadDown => Press::Down,
        Button::DPadLeft => Press::Left,
        Button::DPadRight => Press::Right,
        Button::South => Press::Choose,
        Button::East => Press::Back,
        Button::West => Press::Stop,
        Button::North => Press::Settings,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: Axis = Axis::LeftStickX;
    const Y: Axis = Axis::LeftStickY;

    /// At so many milliseconds.
    struct Clock(Instant);

    impl Clock {
        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }
    }

    fn new() -> (Held<u8>, Clock) {
        (Held::default(), Clock(Instant::now()))
    }

    #[test]
    fn buttons_count_once() {
        let (mut held, t) = new();
        for (button, press) in [
            (Button::South, Some(Press::Choose)),
            (Button::East, Some(Press::Back)),
            (Button::West, Some(Press::Stop)),
            (Button::North, Some(Press::Settings)),
            (Button::Start, None),
        ] {
            assert_eq!(held.take(1, Moved::Down(button), t.at(0)), press);
            assert_eq!(held.take(1, Moved::Up(button), t.at(9)), None);
            assert_eq!(held.next, None);
        }
    }

    #[test]
    fn a_direction_repeats_until_it_is_let_go() {
        let (mut held, t) = new();
        let down = Moved::Down(Button::DPadDown);
        assert_eq!(held.take(1, down, t.at(0)), Some(Press::Down));
        assert_eq!(held.again(t.at(399)), None);
        assert_eq!(held.again(t.at(400)), Some(Press::Down));
        assert_eq!(held.again(t.at(519)), None);
        assert_eq!(held.again(t.at(520)), Some(Press::Down));
        // Another button changes nothing.
        held.take(1, Moved::Up(Button::South), t.at(530));
        assert_eq!(held.again(t.at(640)), Some(Press::Down));
        held.take(1, Moved::Up(Button::DPadDown), t.at(650));
        assert_eq!(held.again(t.at(9000)), None);
    }

    #[test]
    fn the_stick_counts_once_it_is_far_enough() {
        let (mut held, t) = new();
        let mut tilt = |axis, value| held.take(1, Moved::Axis(axis, value), t.at(0));
        assert_eq!(tilt(Y, 0.5), None);
        assert_eq!(tilt(Y, 0.7), Some(Press::Up));
        // It trembles.
        assert_eq!(tilt(Y, 0.5), None);
        assert_eq!(tilt(Y, 0.7), None);
        assert_eq!(tilt(X, 0.9), Some(Press::Right));
        assert_eq!(tilt(X, 0.0), Some(Press::Up));
        assert_eq!(tilt(Y, 0.1), None);
        assert_eq!(tilt(Y, -1.0), Some(Press::Down));
        assert_eq!(tilt(Y, 0.0), None);
        assert_eq!(tilt(X, -1.0), Some(Press::Left));
        assert_eq!(tilt(Axis::RightStickY, -1.0), None);
    }

    #[test]
    fn a_controller_that_is_gone_holds_nothing() {
        let (mut held, t) = new();
        held.take(1, Moved::Axis(Y, 1.0), t.at(0));
        held.take(1, Moved::Gone, t.at(10));
        assert_eq!(held.again(t.at(9000)), None);
        let again = held.take(1, Moved::Axis(Y, 1.0), t.at(9001));
        assert_eq!(again, Some(Press::Up));
    }

    #[test]
    fn a_controller_that_steam_shows_twice_counts_once() {
        let (mut held, t) = new();
        let mut press = |id, ms| held.take(id, Moved::Down(Button::South), t.at(ms));
        assert!(press(1, 0).is_some());
        assert!(press(2, 5).is_none());
        // A quick thumb on one controller.
        assert!(press(1, 100).is_some());
        assert!(press(1, 130).is_some());
        // Two people.
        assert!(press(2, 300).is_some());
    }

    #[test]
    fn nothing_is_looked_for_until_it_is_on() {
        let mut all = Gamepads::new(|| {});
        all.listen(false);
        assert!(all.presses.is_none() && all.pressed().is_none());
    }
}
