//! Clicks that were meant for what was there before.
//!
//! When something opens, closes or moves, the second click of a double click, or one that was already on its way,
//! would land on what is in that place now: another character, or a button that starts a game. Those clicks
//! are dropped before any button sees them.

use std::mem::Discriminant;

use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, plugin::Plugin};

use super::app::{Dialog, LodestoneApp};
use super::top_bar::HEIGHT;

/// Longer than the double click of most systems, which is half a second.
const SECONDS: f64 = 0.6;
/// How far a hand moves between two clicks.
const SAME_PLACE: f32 = 12.0;

#[derive(Clone, Copy)]
enum Place {
    Around(Pos2),
    /// Everything that moved up or down together.
    Below(f32),
    /// Where something floats, or did.
    In(Rect),
}

impl Place {
    fn contains(self, click: Pos2) -> bool {
        match self {
            Self::Around(place) => place.distance(click) < SAME_PLACE,
            Self::Below(top) => click.y > top,
            Self::In(card) => card.contains(click),
        }
    }
}

/// What decides which button is under the mouse.
#[derive(PartialEq)]
pub(super) struct Shown {
    /// Where the part below the bars starts, and how many rows each account
    /// has there.
    top: f32,
    rows: Vec<usize>,
    /// The messages, which float over the rest, and how many games stopped by
    /// themselves.
    card: Option<Rect>,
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
    changed: Vec<(f64, Place)>,
    /// The click in the previous frame.
    last: Option<Pos2>,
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
        self.changed.retain(|(at, _)| now - at < SECONDS);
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
            self.is_down = self.changed.iter().any(|(_, place)| place.contains(*pos));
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
    ctx.with_plugin(|stray: &mut StrayClicks| stray.changed.extend(click));
}

/// Where something changed while nobody clicked.
fn by_itself(shown: &Shown, before: &mut Shown, mouse: Option<Pos2>) -> Vec<Place> {
    let mut places = vec![];
    // Not behind a window that stays where it is.
    if shown.dialog.is_none() && (shown.top, &shown.rows) != (before.top, &before.rows) {
        // The bars that are left moved too.
        places.push(Place::Below(HEIGHT));
    }
    if (shown.card, shown.crashes) != (before.card, before.crashes) {
        places.extend(
            [shown.card, before.card]
                .into_iter()
                .flatten()
                .map(Place::In),
        );
    }
    (before.top, before.card, before.crashes) = (shown.top, shown.card, shown.crashes);
    before.rows.clone_from(&shown.rows);
    if shown != before {
        places.extend(mouse.map(Place::Around));
    }
    places
}

impl LodestoneApp {
    /// At the end of every frame. `top` is where the part below the bars starts.
    pub(super) fn look_for_changes(&self, ctx: &Context, top: f32) {
        let rows = self.shown_accounts().into_iter().map(|account| {
            // Instead of them there can be a line that says why not.
            let characters = account.characters.len().max(1);
            if account.needs_sign_in { 1 } else { characters }
        });
        let shown = Shown {
            top,
            rows: rows.collect(),
            card: self.card,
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
            // Some of what a click changes is only drawn in the next frame.
            let click = click.or(std::mem::replace(&mut stray.last, click));
            let Some(mut before) = stray.shown.take() else {
                stray.shown = Some(shown);
                return;
            };
            if shown != before {
                let places = match click {
                    Some(click) => vec![Place::Around(click)],
                    None => by_itself(&shown, &mut before, mouse),
                };
                let places = places.into_iter().map(|place| (now, place));
                stray.changed.extend(places);
            }
            stray.shown = Some(shown);
        });
    }
}
