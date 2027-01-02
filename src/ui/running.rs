//! The games that run: bringing them to the front, and stopping them.

use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Arc;

use eframe::egui::accesskit::Role;
use eframe::egui::epaint::RectShape;
use eframe::egui::{
    Align, Align2, Color32, Context, Galley, Id, Layout, Pos2, Rect, Response, ScrollArea, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, vec2,
};

use super::app::{LodestoneApp, RunningGame};
use super::{theme, widgets};
use crate::clients::Client;
use crate::clients::launch::Front;

const ROW: f32 = 36.0;
const HEADING: f32 = 34.0;
/// Above the heading, and the least that it can be.
const ABOVE: f32 = 16.0;
const LEAST_ABOVE: f32 = 6.0;
/// Below this many rows, a list that scrolls is no use.
const LEAST_ROWS: f32 = 3.0;
/// A question in the place of a row, without its explanation.
const QUESTION: f32 = 92.0;
/// The seconds that a game gets to close without a question of its own.
const ASKS_WITHIN: f64 = 1.5;
/// The frames until the panel has the height of a new question.
const SETTLED: u8 = 3;
/// A click this many seconds after another at the same place belongs to it.
/// Longer than the double click of most systems, which is half a second.
const SECOND_CLICK: f64 = 0.6;
/// How far a hand moves between those two.
const SAME_PLACE: f32 = 12.0;
/// Around the texts and buttons of a question.
const INSET: f32 = 8.0;

/// The question whether to stop these games.
pub(super) struct AskedToStop {
    pub games: Vec<u64>,
    /// Asked in the line of this group, not in those of its characters.
    pub group: Option<usize>,
    /// Gets the keyboard back when the answer is no.
    back: Option<Id>,
    /// In how many frames it was shown, up to `SETTLED`.
    frames: u8,
}

/// The mouse when a question appeared or went away. Something else to click
/// can be in its place then.
pub(super) struct Turned {
    at: f64,
    place: Pos2,
}

pub(super) enum Answer {
    Keep,
    Stop,
}

/// What a screen reader says for bringing a game to the front.
pub(super) fn show_name(client: &str, character: &str) -> String {
    format!("Show {client} as {character}")
}

impl LodestoneApp {
    /// At the bottom when there is room, else after the rest. `room` is what is
    /// left below the rest when nothing is scrolled.
    pub(super) fn running_now(&mut self, ui: &mut Ui, room: f32) {
        if self.running.is_empty() {
            return;
        }
        let asks_for_all = self.asks_for_several();
        let asks = self.asked_to_stop.is_some();
        let asking = QUESTION + self.explanation(ui).size().y;
        let question = if asks_for_all { asking } else { 0.0 };
        let mut rows = ROW * self.running.len() as f32;
        if asks && !asks_for_all {
            rows += asking - ROW;
        }
        let room = room - HEADING - question;
        let above = (room - rows).clamp(LEAST_ABOVE, ABOVE);
        let room = room - above;
        // With less room, the whole panel scrolls.
        let scrolls = rows > room && room >= LEAST_ROWS * ROW;
        let shown = if scrolls { room } else { rows };
        ui.add_space((room - shown).max(0.0) + above);
        let top = ui.cursor().top();
        let backdrop = ui.painter().add(Shape::Noop);
        self.running_heading(ui);
        if asks_for_all {
            self.question(ui);
        }
        if scrolls {
            ScrollArea::vertical()
                .id_salt("running")
                .max_height(shown)
                .show(ui, |ui| self.running_rows(ui));
        } else {
            self.running_rows(ui);
        }
        if self.prefs.god.is_some() {
            // The symbol of the banner can be behind it.
            let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.min_rect().bottom());
            let (fill, edge) = (theme::now().card, theme::now().frame);
            let edge = Stroke::new(1.0, edge.gamma_multiply(0.6));
            let rect = rect.expand2(vec2(9.0, 7.0));
            let shape = RectShape::new(rect, 2, fill.gamma_multiply(0.9), edge, StrokeKind::Inside);
            ui.painter().set(backdrop, shape);
        }
    }

    fn running_heading(&mut self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), HEADING);
        let (rect, title) = ui.allocate_exact_size(size, Sense::hover());
        let count = self.running.len();
        let text = match count {
            1 => "Running now".to_owned(),
            _ => format!("Running now: {count}"),
        };
        title.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &text));
        let font = theme::semibold(16.0);
        widgets::line_in(ui, rect, Align::Min, &text, font, theme::now().gold);
        let can_stop = self.running.iter().filter(|g| !g.stopping).count();
        if can_stop < 2 {
            return;
        }
        let place = rect.with_min_x(rect.right() - 72.0);
        if stop_text(ui, place, Align::Max, "Stop all", "Stop all games", "all") {
            let all = self.running.iter().filter(|game| !game.stopping);
            let all = all.map(|game| game.id).collect();
            self.ask_to_stop(ui, all, "all");
        }
    }

    fn running_rows(&mut self, ui: &mut Ui) {
        let mut shown = None;
        let mut stop = None;
        let asked = match &self.asked_to_stop {
            Some(asked) if asked.games.len() == 1 => asked.games.first().copied(),
            _ => None,
        };
        let ids: Vec<_> = self.running.iter().map(|game| game.id).collect();
        for id in ids {
            if asked == Some(id) {
                self.question(ui);
                continue;
            }
            let Some(game) = self.running.iter().find(|game| game.id == id) else {
                continue;
            };
            let top = ui.cursor().top();
            let (wants_front, wants_stop) = running_row(ui, game);
            let row = ui.cursor().with_min_y(top).with_max_y(top + ROW);
            self.pad.games_in(ui, row, (!game.stopping).then_some(id));
            if let Some(front) = game.front.clone().filter(|_| wants_front) {
                shown = Some((game.client, front));
            }
            if wants_stop {
                stop = Some(id);
            }
        }
        if let Some((client, front)) = shown
            && !self.is_second_click(ui.ctx())
        {
            self.show_game(client, &front);
        }
        if let Some(id) = stop {
            self.ask_to_stop(ui, vec![id], id);
        }
    }

    /// Whether the question is about more than one game.
    fn asks_for_several(&self) -> bool {
        let asked = self.asked_to_stop.as_ref();
        asked.is_some_and(|asked| asked.games.len() > 1)
    }

    /// `key` is that of the button for it, in the same `ui`.
    pub(super) fn ask_to_stop(&mut self, ui: &Ui, games: Vec<u64>, key: impl Hash + Debug) {
        if self.is_second_click(ui.ctx()) {
            return;
        }
        self.remember_click(ui.ctx());
        let button = ui.make_persistent_id(("stop", key));
        let by_keyboard = ui.memory(|memory| memory.has_focus(button));
        self.ask_to_stop_from(games, by_keyboard.then_some(button));
    }

    /// `back` gets the keyboard after the question, which takes it then.
    pub(super) fn ask_to_stop_from(&mut self, games: Vec<u64>, back: Option<Id>) {
        self.asked_to_stop = Some(AskedToStop {
            games,
            group: None,
            back,
            frames: 0,
        });
    }

    /// The question comes in the line of the group.
    pub(super) fn ask_to_stop_group(
        &mut self,
        ui: &Ui,
        at: usize,
        games: Vec<u64>,
        button: &Response,
    ) {
        self.remember_click(ui.ctx());
        self.asked_to_stop = Some(AskedToStop {
            games,
            group: Some(at),
            back: button.has_focus().then_some(button.id),
            frames: 0,
        });
    }

    /// What is under the mouse changes: see `is_second_click`.
    pub(super) fn remember_click(&mut self, ctx: &Context) {
        self.turned = ctx.input(|i| {
            let place = i.pointer.interact_pos().filter(|_| i.pointer.any_click())?;
            Some(Turned { at: i.time, place })
        });
    }

    /// Whether this click was meant for what was here before.
    pub(super) fn is_second_click(&mut self, ctx: &Context) -> bool {
        let Some(turned) = &self.turned else {
            return false;
        };
        let is_second = ctx.input(|i| {
            let here = i.pointer.interact_pos().filter(|_| i.pointer.any_click());
            i.time - turned.at < SECOND_CLICK
                && here.is_some_and(|here| here.distance(turned.place) < SAME_PLACE)
        });
        if is_second {
            // There can be a third.
            self.remember_click(ctx);
        }
        is_second
    }

    pub(super) fn forget_to_stop(&mut self, closed: u64) {
        if let Some(asked) = &mut self.asked_to_stop {
            asked.games.retain(|id| *id != closed);
            if asked.games.is_empty() {
                self.asked_to_stop = None;
                self.went_away = true;
            }
        }
    }

    /// What stopping would do: a question, and an explanation.
    pub(super) fn stop_question(&self) -> (String, String) {
        let asked = self.asked_to_stop.as_ref();
        let ids = asked.map_or(&[][..], |asked| &asked.games);
        let games = self.running.iter().filter(|game| ids.contains(&game.id));
        let games: Vec<_> = games.collect();
        let Some(first) = games.first() else {
            return Default::default();
        };
        let is_one = games.iter().all(|g| g.character_id == first.character_id);
        let question = match games[..] {
            [one] => format!("Stop {}?", one.client),
            [one, two] if is_one && one.client != two.client => {
                format!("Stop {} and {}?", one.client, two.client)
            }
            _ => stop_all(games.len()),
        };
        let explanation = match games.len() {
            _ if is_one => format!("{} stops playing at once.", first.character),
            2 => "Both of them stop playing at once.".into(),
            _ => "All of them stop playing at once.".into(),
        };
        (question, explanation)
    }

    /// The two answers, from the right.
    pub(super) fn stop_answers(&mut self, ui: &mut Ui) -> Option<Answer> {
        let asked = self.asked_to_stop.as_ref();
        let stop = match asked.map_or(0, |asked| asked.games.len()) {
            0 | 1 => "Stop game",
            2 => "Stop both",
            _ => "Stop all",
        };
        let (stop, keep) = widgets::two_buttons(ui, stop, "Keep playing");
        if let Some(asked) = &mut self.asked_to_stop
            && asked.frames < SETTLED
        {
            if asked.frames == 0 && asked.back.is_some() {
                keep.request_focus();
            }
            asked.frames += 1;
            ui.request_repaint();
        }
        let answer = match (keep.clicked(), stop.clicked()) {
            (true, _) => Answer::Keep,
            (_, true) => Answer::Stop,
            _ => return None,
        };
        // The second click of two on the cross lands here.
        (!self.is_second_click(ui.ctx())).then_some(answer)
    }

    pub(super) fn answer_stop(&mut self, ctx: &Context, answer: Option<Answer>) {
        let Some(answer) = answer else { return };
        let Some(asked) = self.asked_to_stop.take() else {
            return;
        };
        self.remember_click(ctx);
        // After Stop, that is where it says "Stopping".
        if let Some(back) = asked.back {
            ctx.memory_mut(|memory| memory.request_focus(back));
        }
        if matches!(answer, Answer::Stop) {
            let now = ctx.input(|i| i.time);
            let games = self.running.iter_mut();
            for game in games.filter(|game| asked.games.contains(&game.id)) {
                game.stopping = true;
                let asks = game.client == Client::RuneLite.name() && game.front.is_some();
                game.show_at = asks.then_some(now + ASKS_WITHIN);
                game.stop.stop();
            }
        }
    }

    /// While the character is logged in, RuneLite first asks whether it really
    /// must close. That can be behind Lodestone.
    pub(super) fn show_stopping(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if std::mem::take(&mut self.went_away) {
            // A click that comes now was still meant for the question.
            let place = ctx.input(|i| i.pointer.latest_pos());
            self.turned = place.map(|place| Turned { at: now, place });
        }
        let mut is_shown = false;
        for game in &mut self.running {
            let Some(at) = game.show_at else { continue };
            if now < at {
                ctx.request_repaint_after_secs((at - now) as f32);
                continue;
            }
            game.show_at = None;
            is_shown |= game.front.as_ref().is_some_and(Front::show);
        }
        if is_shown {
            self.say(
                "If RuneLite asks whether to close, choose OK. Then it also saves your settings."
                    .to_owned(),
            );
        }
    }

    /// What stopping does. On two lines in a narrow panel.
    fn explanation(&self, ui: &Ui) -> Arc<Galley> {
        let (_, text) = self.stop_question();
        let width = ui.available_width() - 2.0 * INSET;
        let (font, color) = (theme::regular(14.0), theme::now().weak_text);
        widgets::lines(ui, &text, font, color, width, 2)
    }

    /// In the play panel, in the place of a row.
    fn question(&mut self, ui: &mut Ui) {
        let (question, explanation) = self.stop_question();
        let below = self.explanation(ui);
        let size = vec2(ui.available_width(), QUESTION + below.size().y);
        let (rect, label) = ui.allocate_exact_size(size, Sense::hover());
        let spoken = format!("{question} {explanation}");
        label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
        if self
            .asked_to_stop
            .as_ref()
            .is_some_and(|asked| asked.frames < SETTLED)
        {
            // It is higher than the row was, which the panel only knows in
            // the next frame.
            label.scroll_to_me(None);
        }
        let card = rect.shrink2(vec2(0.0, 3.0));
        let edge = Stroke::new(1.0, theme::now().frame);
        let painter = ui.painter();
        painter.rect(card, 2.0, theme::now().card, edge, StrokeKind::Inside);
        let inside = card.shrink2(vec2(INSET, 8.0));
        let first = inside.with_max_y(inside.top() + 22.0);
        let (font, color) = (theme::semibold(16.0), theme::now().text);
        let whole = widgets::lines(ui, &question, font.clone(), color, f32::INFINITY, 1);
        let asked = self.asked_to_stop.as_ref().map_or(0, |a| a.games.len());
        let question = match whole.size().x > first.width() {
            true => stop_all(asked),
            false => question,
        };
        widgets::line_in(ui, first, Align::Min, &question, font, color);
        let at = first.left_bottom() + vec2(0.0, 2.0);
        ui.painter().galley(at, below, theme::now().weak_text);
        let buttons = inside.with_min_y(inside.bottom() - widgets::ROW);
        let layout = Layout::right_to_left(Align::Center);
        let place = UiBuilder::new().max_rect(buttons).layout(layout);
        let mut inside = ui.new_child(place);
        inside.spacing_mut().item_spacing.x = 8.0;
        let answer = self.stop_answers(&mut inside);
        self.answer_stop(ui.ctx(), answer);
    }
}

/// The question about several games, without their names.
fn stop_all(count: usize) -> String {
    match count {
        2 => "Stop both games?".into(),
        _ => format!("Stop all {count} games?"),
    }
}

/// Returns whether to bring it to the front, and whether to stop it.
fn running_row(ui: &mut Ui, game: &RunningGame) -> (bool, bool) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (row, cross) = rect.split_left_right_at_x(rect.right() - ROW);
    let mut wants_front = false;
    if game.front.is_some() {
        let name = show_name(game.client, &game.character);
        let shown = widgets::area(ui, row, ("running", game.id), &name);
        if shown.hovered() {
            let fill = theme::now().fixed_stroke;
            ui.painter().rect_filled(row, 0.0, fill);
        }
        widgets::focus_ring(ui, &shown);
        wants_front = shown.clicked();
        shown.on_hover_text("Bring it to the front");
    } else {
        let spoken = format!("{}, {}", game.character, game.client);
        let id = ui.scope_id().with(("running", game.id));
        let label = ui.interact(row, id, Sense::hover());
        label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    }
    let line = Stroke::new(1.0, theme::HAIRLINE);
    ui.painter().hline(rect.x_range(), rect.top(), line);
    let (text, color) = if game.stopping {
        ("Stopping…", theme::now().weak_text)
    } else {
        (game.client, theme::now().good)
    };
    let what = widgets::lines(ui, text, theme::regular(14.0), color, row.width(), 1);
    let at = Align2::RIGHT_CENTER.align_size_within_rect(what.size(), row);
    ui.painter().galley(at.min, what, color);
    let left = row.with_max_x(at.left() - 8.0);
    widgets::name_in(ui, left, &game.character, 16.0, theme::now().text);
    if game.stopping {
        let name = format!("Stopping {} as {}", game.client, game.character);
        stopping(ui, rect, game.id, &name);
        return (wants_front, false);
    }
    let name = format!("Stop {} as {}", game.client, game.character);
    let stop = widgets::area(ui, cross, ("stop", game.id), &name);
    let color = if stop.hovered() {
        Color32::WHITE
    } else {
        theme::now().gold
    };
    widgets::cross(ui.painter(), cross.center(), color);
    widgets::focus_ring(ui, &stop);
    let wants_stop = stop.clicked();
    stop.on_hover_text("Stop this game");
    (wants_front, wants_stop)
}

/// In the place of what was clicked, so that the keyboard stays there.
pub(super) fn stopping(ui: &Ui, place: Rect, key: impl Hash + Debug, name: &str) {
    let id = ui.make_persistent_id(("stop", key));
    let status = ui.interact(place, id, Sense::focusable_noninteractive());
    status.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    widgets::focus_ring(ui, &status);
}

/// Text to click at a fixed place. `ask_to_stop` gets the same `key`.
pub(super) fn stop_text(
    ui: &mut Ui,
    place: Rect,
    align: Align,
    text: &str,
    name: &str,
    key: impl Hash + Debug,
) -> bool {
    let stop = widgets::area(ui, place, ("stop", key), name);
    let color = if stop.hovered() {
        theme::now().text
    } else {
        theme::now().link
    };
    widgets::line_in(ui, place, align, text, theme::semibold(14.0), color);
    widgets::focus_ring(ui, &stop);
    stop.clicked()
}
