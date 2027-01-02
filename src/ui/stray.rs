//! Clicks that were meant for what was there before.
//!
//! When something opens, closes or moves, the second click of a double click, or one that was already on its way,
//! would land on what is in that place now: another character, or a button that starts a game. Those clicks
//! are dropped before any button sees them.

use std::mem::Discriminant;

use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, plugin::Plugin};

use super::app::{Dialog, LodestoneApp};

/// Longer than the double click of most systems, which is half a second.
const SECONDS: f64 = 0.6;
/// How far a hand moves between two clicks.
const SAME_PLACE: f32 = 12.0;

#[derive(Clone, Copy)]
enum Place {
    Around(Pos2),
    /// Everything that moved up or down together.
    Below(f32),
}

impl Place {
    fn contains(self, click: Pos2) -> bool {
        match self {
            Self::Around(place) => place.distance(click) < SAME_PLACE,
            Self::Below(top) => click.y > top,
        }
    }
}

/// What decides which button is under the mouse.
#[derive(PartialEq)]
pub(super) struct Shown {
    /// Where the part below the bars starts, and how many accounts and
    /// characters it has.
    top: f32,
    rows: (usize, usize),
    has_message: bool,
    crashes: usize,
    has_menu: bool,
    dialog: Option<(Discriminant<Dialog>, bool)>,
    asked_to_stop: Option<Vec<u64>>,
    asks_to_clear: bool,
    is_simple: bool,
}

#[derive(Default)]
pub(super) struct StrayClicks {
    shown: Option<Shown>,
    changed: Option<(f64, Place)>,
    /// The button went down in a click that is dropped.
    is_down: bool,
}

impl Plugin for StrayClicks {
    fn debug_name(&self) -> &'static str {
        "stray clicks"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        // As egui counts it.
        let time = ctx.input(|i| i.time) + f64::from(input.predicted_dt);
        let now = input.time.unwrap_or(time);
        input.events.retain(|event| {
            let Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                ..
            } = event
            else {
                return true;
            };
            if !pressed {
                return !std::mem::take(&mut self.is_down);
            }
            self.is_down = self
                .changed
                .is_some_and(|(at, place)| now - at < SECONDS && place.contains(*pos));
            if self.is_down {
                // There can be a third.
                self.changed = Some((now, Place::Around(*pos)));
            }
            !self.is_down
        });
    }
}

/// For a button that gets another meaning, which `Shown` doesn't tell.
pub(super) fn after_click(ctx: &Context) {
    let click = ctx.input(|i| {
        let place = i.pointer.interact_pos().filter(|_| i.pointer.any_click())?;
        Some((i.time, Place::Around(place)))
    });
    if click.is_some() {
        ctx.with_plugin(|stray: &mut StrayClicks| stray.changed = click);
    }
}

impl LodestoneApp {
    /// At the end of every frame. `top` is where the part below the bars starts.
    pub(super) fn look_for_changes(&self, ctx: &Context, top: f32) {
        let characters = self.accounts.iter().map(|a| a.characters.len()).sum();
        let shown = Shown {
            top,
            rows: (self.accounts.len(), characters),
            has_message: self.message.is_some(),
            crashes: self.crashes.len(),
            has_menu: ctx.any_popup_open(),
            dialog: self.dialog.as_ref().map(|dialog| {
                let asks = match dialog {
                    Dialog::Account { removing, .. } => *removing,
                    Dialog::Group => self.group_draft.asks_to_delete,
                    _ => false,
                };
                (std::mem::discriminant(dialog), asks)
            }),
            asked_to_stop: self.asked_to_stop.as_ref().map(|asked| asked.games.clone()),
            asks_to_clear: self.game_files.asks,
            is_simple: self.prefs.simple_view,
        };
        let (now, click, mouse) = ctx.input(|i| {
            let mouse = i.pointer.latest_pos();
            (i.time, mouse.filter(|_| i.pointer.any_click()), mouse)
        });
        ctx.with_plugin(|stray: &mut StrayClicks| {
            let Some(before) = stray.shown.replace(shown) else {
                return;
            };
            let shown = stray.shown.as_ref();
            if shown == Some(&before) {
                return;
            }
            // By itself, and not behind a window that stays where it is.
            let has_moved = shown.is_some_and(|shown| {
                shown.dialog.is_none() && (shown.top, shown.rows) != (before.top, before.rows)
            });
            let place = match (click, mouse) {
                (Some(click), _) => Some(Place::Around(click)),
                _ if has_moved => Some(Place::Below(top.min(before.top))),
                (None, mouse) => mouse.map(Place::Around),
            };
            if let Some(place) = place {
                stray.changed = Some((now, place));
            }
        });
    }
}
