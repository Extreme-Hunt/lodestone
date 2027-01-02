//! Presses on a controller, for the window.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::Thread;
use std::time::{Duration, Instant};

use gilrs::ev::filter::{Filter, axis_dpad_to_button};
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
    thread: Option<Thread>,
}

impl<W: Fn() + Send + 'static> Gamepads<W> {
    pub fn new(wake: W) -> Self {
        Self {
            wake: Some(wake),
            is_on: Arc::default(),
            presses: None,
            thread: None,
        }
    }

    fn forget(&mut self) {
        let old = self.presses.iter().flat_map(Receiver::try_iter);
        old.for_each(drop);
    }
}

impl<W: Fn() + Send + 'static> Gamepad for Gamepads<W> {
    fn listen(&mut self, on: bool) {
        let was_on = self.is_on.swap(on, Ordering::Relaxed);
        if on == was_on {
            return;
        }
        // From before.
        self.forget();
        if let Some(wake) = self.wake.take_if(|_| on) {
            let (sender, presses) = channel();
            self.presses = Some(presses);
            let is_on = self.is_on.clone();
            // Without it, Lodestone works as before.
            let thread = std::thread::Builder::new()
                .name("lodestone-gamepads".into())
                .spawn(move || follow(&sender, &is_on, wake));
            self.thread = thread.ok().map(|thread| thread.thread().clone());
        } else if let Some(thread) = self.thread.as_ref().filter(|_| on) {
            thread.unpark();
        }
    }

    fn pressed(&mut self) -> Option<Press> {
        let press = self.presses.as_ref()?.try_recv().ok();
        press.filter(|_| self.is_on.load(Ordering::Relaxed))
    }
}

/// Only Windows is asked again and again which controllers there are, so there
/// everything stops while nobody listens. Elsewhere waiting costs nothing, and
/// on macOS a part that was started never ends.
const STOPS: bool = cfg!(windows);
/// How long it goes on after that.
const STOPS_WITHIN: Duration = Duration::from_millis(500);
/// When the system says "something" without end, as Linux does for a controller
/// that was just unplugged: after so many times there is a pause each time.
const MANY: u32 = 100;
const PAUSE: Duration = Duration::from_millis(20);

/// Until the window is gone.
fn follow(presses: &Sender<Press>, is_on: &AtomicBool, wake: impl Fn()) {
    loop {
        if let Err(e) = follow_while_on(presses, is_on, &wake) {
            return log::note("following the controllers", &e);
        }
        while !is_on.load(Ordering::Relaxed) {
            std::thread::park();
        }
    }
}

fn follow_while_on(
    presses: &Sender<Press>,
    is_on: &AtomicBool,
    wake: &impl Fn(),
) -> Result<(), String> {
    // Its own filters make every tremble of the stick start the wait again.
    let builder = GilrsBuilder::new()
        .with_force_feedback(false)
        .with_default_filters(false)
        .set_update_state(false);
    let mut all = builder.build().map_err(|e| e.to_string())?;
    let mut held = Held::default();
    let mut at_once = 0;
    loop {
        let before = Instant::now();
        let wait = held.next_in(before);
        let longest = STOPS.then_some(STOPS_WITHIN);
        let wait = wait.into_iter().chain(longest).min();
        let event = all.next_event_blocking(wait);
        let event = event.filter_ev(&axis_dpad_to_button, &mut all);
        if let Some(event) = &event {
            all.update(event);
        }
        let now = Instant::now();
        let is_empty = event.is_none() && wait.is_none_or(|wait| now - before < wait);
        at_once = if is_empty && now - before < Duration::from_millis(1) {
            at_once + 1
        } else {
            0
        };
        if at_once > MANY {
            std::thread::sleep(PAUSE);
        }
        let what = event.and_then(|event| Some((event.id, moved(event.event)?)));
        let press = what.and_then(|(id, what)| held.take(id, what, now));
        let press = press.or_else(|| held.again(now));
        if !is_on.load(Ordering::Relaxed) {
            if STOPS {
                return Ok(());
            }
            held.held = None;
            continue;
        }
        if let Some(press) = press {
            if presses.send(press).is_err() {
                return Err("the window is gone".into());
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

/// The left stick of one controller.
#[derive(Default)]
struct Stick {
    x: f32,
    y: f32,
    towards: Option<Press>,
}

impl Stick {
    /// A new direction.
    fn tilt(&mut self) -> Option<Press> {
        let (x, y) = (self.x, self.y);
        let far = x.abs().max(y.abs());
        if far < NEAR {
            self.towards = None;
            return None;
        }
        let towards = match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
            (true, true, _) => Press::Right,
            (true, false, _) => Press::Left,
            (false, _, true) => Press::Up,
            (false, _, false) => Press::Down,
        };
        // Around a corner it is a new direction only when it is far again.
        if far < FAR || self.towards == Some(towards) {
            return None;
        }
        self.towards = Some(towards);
        self.towards
    }
}

/// A direction that is held, and when it counts again.
struct Direction<Id> {
    of: Id,
    press: Press,
    next: Instant,
}

struct Held<Id = GamepadId> {
    sticks: HashMap<Id, Stick>,
    held: Option<Direction<Id>>,
    last: Option<(Id, Press, Instant)>,
}

impl<Id> Default for Held<Id> {
    fn default() -> Self {
        Self {
            sticks: HashMap::new(),
            held: None,
            last: None,
        }
    }
}

impl<Id: Copy + Eq + Hash> Held<Id> {
    fn take(&mut self, id: Id, what: Moved, now: Instant) -> Option<Press> {
        let press = match what {
            Moved::Down(button) => of(button)?,
            Moved::Up(button) => {
                if let Some(press) = of(button) {
                    self.let_go(id, |held| held == press);
                }
                return None;
            }
            Moved::Axis(axis, value) => {
                let stick = self.sticks.entry(id).or_default();
                match axis {
                    Axis::LeftStickX => stick.x = value,
                    Axis::LeftStickY => stick.y = value,
                    _ => return None,
                }
                let was = stick.towards;
                let new = stick.tilt();
                if stick.towards.is_none() {
                    self.let_go(id, |held| Some(held) == was);
                }
                new?
            }
            Moved::Gone => {
                self.sticks.remove(&id);
                self.let_go(id, |_| true);
                return None;
            }
        };
        let is_same = self.last.is_some_and(|(other, before, at)| {
            other != id && before == press && now.saturating_duration_since(at) < SAME
        });
        if is_same {
            return None;
        }
        self.last = Some((id, press, now));
        if is_direction(press) {
            let next = now + FIRST;
            self.held = Some(Direction {
                of: id,
                press,
                next,
            });
        }
        Some(press)
    }

    fn let_go(&mut self, id: Id, is_it: impl Fn(Press) -> bool) {
        self.held.take_if(|held| held.of == id && is_it(held.press));
    }

    fn next_in(&self, now: Instant) -> Option<Duration> {
        let held = self.held.as_ref()?;
        // gilrs waits whole milliseconds, and would be too early.
        let left = held.next.saturating_duration_since(now).as_micros();
        Some(Duration::from_millis(left.div_ceil(1000) as u64))
    }

    /// For a direction that is still held.
    fn again(&mut self, now: Instant) -> Option<Press> {
        let held = self.held.as_mut().filter(|held| held.next <= now)?;
        held.next = now + NEXT;
        Some(held.press)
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
            assert!(held.held.is_none());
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
    fn a_wait_is_never_too_short() {
        let (mut held, t) = new();
        held.take(1, Moved::Axis(Y, -1.0), t.at(0));
        let just_before = t.at(400) - Duration::from_micros(300);
        assert_eq!(held.next_in(just_before), Some(Duration::from_millis(1)));
        assert_eq!(held.next_in(t.at(400)), Some(Duration::ZERO));
    }

    /// The second one is always a little behind.
    #[test]
    fn a_stick_that_steam_shows_twice_counts_once() {
        let (mut held, t) = new();
        let mut tilt = |id, value, ms| held.take(id, Moved::Axis(Y, value), t.at(ms));
        assert_eq!(tilt(1, -1.0, 0), Some(Press::Down));
        assert_eq!(tilt(2, -1.0, 5), None);
        assert_eq!(tilt(1, 0.0, 200), None);
        assert_eq!(tilt(2, -0.9, 212), None);
        assert_eq!(tilt(2, 0.0, 216), None);
        assert_eq!(held.again(t.at(9000)), None);
    }

    #[test]
    fn nothing_is_looked_for_until_it_is_on() {
        let mut all = Gamepads::new(|| {});
        all.listen(false);
        assert!(all.presses.is_none() && all.pressed().is_none());
    }

    /// The window can be too late to take them.
    #[test]
    fn presses_dont_count_once_it_is_off() {
        let (sender, presses) = channel();
        let mut all = Gamepads::new(|| {});
        (all.wake, all.presses) = (None, Some(presses));
        all.listen(true);
        for on in [false, true] {
            sender.send(Press::Choose).unwrap();
            assert_eq!(all.pressed(), Some(Press::Choose));
            all.listen(true);
            sender.send(Press::Choose).unwrap();
            sender.send(Press::Choose).unwrap();
            all.listen(false);
            assert_eq!(all.pressed(), None);
            sender.send(Press::Choose).unwrap();
            assert_eq!(all.pressed(), None, "one that was on its way");
            sender.send(Press::Choose).unwrap();
            all.listen(on);
            all.listen(true);
            assert_eq!(all.pressed(), None);
        }
    }
}
