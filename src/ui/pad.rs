//! Lodestone with a controller. It does what the keyboard does: the arrows move
//! the focus, A is Enter and B is Escape.

use eframe::egui::{
    self, Align, Align2, Context, Event, FocusDirection, Id, Key, Modifiers, Popup, Rect, Sense,
    Stroke, Ui, vec2,
};

use super::app::{Dialog, LodestoneApp};
use super::running::Answer;
use super::{theme, widgets};
use crate::gamepad::{Gamepad, Press};

/// The bar with what the buttons do.
pub(super) const BAR: f32 = 44.0;

pub(super) struct Pad {
    gamepad: Box<dyn Gamepad>,
    /// Instead of the mouse or the keyboard, the last time.
    pub is_used: bool,
    /// Play, where the focus starts.
    start: Option<Id>,
    /// What A does, when that is more than choosing.
    does: Option<String>,
    /// Of the character that has the focus.
    games: Vec<u64>,
}

impl Pad {
    pub fn new(gamepad: Box<dyn Gamepad>) -> Self {
        Self {
            gamepad,
            is_used: false,
            start: None,
            does: None,
            games: vec![],
        }
    }

    /// The first of these in a frame is where the focus starts.
    pub fn can_start(&mut self, play: Id) {
        self.start.get_or_insert(play);
    }

    /// For a button that has the focus.
    pub fn does(&mut self, what: &str) {
        self.does = Some(what.to_owned());
    }

    /// Whoever is in `row` has these games.
    pub fn games_in(&mut self, ui: &Ui, row: Rect, games: impl IntoIterator<Item = u64>) {
        let focused = ui.memory(|memory| memory.focused());
        let focused = focused.and_then(|id| ui.ctx().read_response(id));
        if focused.is_some_and(|it| row.contains(it.rect.center())) {
            self.games = games.into_iter().collect();
        }
    }
}

impl LodestoneApp {
    /// Before the window is drawn.
    pub(super) fn follow_gamepad(&mut self, ctx: &Context) {
        let has_focus = !self.in_tray && ctx.input(|i| i.focused);
        self.pad.gamepad.listen(self.prefs.controller && has_focus);
        let uses_other = |event: &Event| {
            matches!(
                event,
                Event::Key { .. } | Event::PointerMoved(_) | Event::PointerButton { .. }
            )
        };
        if ctx.input(|i| i.events.iter().any(uses_other)) || !self.prefs.controller {
            self.pad.is_used = false;
        }
        // One in every frame: the next one depends on what this one does.
        if let Some(press) = self.pad.gamepad.pressed() {
            self.pad.is_used = true;
            self.take_press(ctx, press);
            ctx.request_repaint();
        }
        self.pad.start = None;
        self.pad.does = None;
        self.pad.games.clear();
    }

    fn take_press(&mut self, ctx: &Context, press: Press) {
        let focused = ctx.memory(|memory| memory.focused());
        // Something in front of the rest.
        let is_covered = self.dialog.is_some() || Popup::is_any_open(ctx);
        let towards = match press {
            Press::Up => FocusDirection::Up,
            Press::Down => FocusDirection::Down,
            Press::Left => FocusDirection::Left,
            Press::Right => FocusDirection::Right,
            Press::Choose if focused.is_some() => return push(ctx, Key::Enter),
            Press::Choose => FocusDirection::Next,
            Press::Back if is_covered => return push(ctx, Key::Escape),
            Press::Back => return self.keep_playing(ctx),
            _ if is_covered || self.asked_to_stop.is_some() => return,
            Press::Settings => {
                let back = focused.or(self.pad.start);
                return self.open_dialog_from(Dialog::Settings(self.settings_page), back);
            }
            Press::Stop => return self.stop_with_gamepad(focused.or(self.pad.start)),
        };
        ctx.memory_mut(|memory| match self.pad.start {
            _ if focused.is_some() => memory.move_focus(towards),
            Some(play) if !is_covered => memory.request_focus(play),
            _ => memory.move_focus(FocusDirection::Next),
        });
    }

    /// The games that X stops: of who has the focus, or the only one.
    fn games_to_stop(&self) -> Vec<u64> {
        if !self.pad.games.is_empty() {
            return self.pad.games.clone();
        }
        match self.stoppable()[..] {
            [only] => vec![only],
            _ => vec![],
        }
    }

    /// Those that have a place in this view for the question.
    fn stoppable(&self) -> Vec<u64> {
        let shown = self.shown_accounts();
        let is_shown = |id: &str| {
            let mut all = shown.iter().flat_map(|account| &account.characters);
            all.any(|character| character.account_id == id)
        };
        let all = self.running.iter().filter(|game| !game.stopping);
        let here = all.filter(|game| !self.prefs.simple_view || is_shown(&game.character_id));
        here.map(|game| game.id).collect()
    }

    fn stop_with_gamepad(&mut self, back: Option<Id>) {
        let games = self.games_to_stop();
        if !games.is_empty() {
            self.ask_to_stop_from(games, back);
        } else if !self.stoppable().is_empty() {
            self.say("Go to the character whose game you want to stop");
        }
    }

    fn keep_playing(&mut self, ctx: &Context) {
        if self.asked_to_stop.is_some() {
            self.answer_stop(ctx, Some(Answer::Keep));
        }
    }

    /// What the buttons do, at the bottom of Quick launch.
    pub(super) fn gamepad_bar(&mut self, ui: &mut Ui, bar: Rect) {
        let painter = ui.painter();
        painter.rect_filled(bar, 0.0, theme::now().plate);
        let edge = Stroke::new(1.0, theme::now().inner_frame);
        painter.hline(bar.x_range(), bar.top(), edge);
        let does = self.pad.does.clone().unwrap_or_else(|| "Choose".into());
        let mut others = vec![("Y", "Settings")];
        if !self.games_to_stop().is_empty() {
            others.push(("X", "Stop game"));
        }
        others.push(("B", "Back"));
        let mut rest = bar.shrink2(vec2(20.0, 0.0));
        for (button, text) in others {
            let width = hint_width(ui, text);
            hint(ui, rest.with_min_x(rest.right() - width), button, text);
            rest.max.x -= width + 20.0;
        }
        hint(ui, rest, "A", &does);
    }
}

/// From its left side to its text.
const LETTER: f32 = 30.0;

fn hint_width(ui: &Ui, text: &str) -> f32 {
    let (font, color) = (theme::regular(15.0), theme::now().text);
    let text = widgets::lines(ui, text, font, color, f32::INFINITY, 1);
    LETTER + text.size().x.ceil() + 1.0
}

fn hint(ui: &mut Ui, place: Rect, button: &str, text: &str) {
    let center = place.left_center() + vec2(11.0, 0.0);
    let now = theme::now();
    ui.painter().circle_filled(center, 11.0, now.gold);
    let font = theme::semibold(14.0);
    ui.painter()
        .text(center, Align2::CENTER_CENTER, button, font, now.plate);
    let after = place.with_min_x(place.left() + LETTER);
    widgets::line_in(ui, after, Align::Min, text, theme::regular(15.0), now.text);
    let label = ui.interact(
        place,
        ui.scope_id().with(("gamepad", button)),
        Sense::hover(),
    );
    let spoken = format!("{button}: {text}");
    let role = egui::accesskit::Role::Label;
    label.widget_info(|| egui::WidgetInfo::labeled(role, true, &spoken));
}

/// As if it was pressed on the keyboard.
fn push(ctx: &Context, key: Key) {
    let event = Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    ctx.input_mut(|input| input.events.push(event));
}
