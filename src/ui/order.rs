//! Moving accounts up and down, and characters within their account: a grip to
//! drag, or to move with the up and down keys. The full and the simple view both
//! have it.

use eframe::egui::accesskit::Role;
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    CursorIcon, EventFilter, Id, Key, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};

use super::app::LodestoneApp;
use super::{theme, widgets};
use crate::auth::api::Character;
use crate::settings::AccountEntry;

/// How close to the edge of a list a drag makes it scroll.
const NEAR_EDGE: f32 = 40.0;

/// What can change places, as it is on screen from top to bottom.
pub(super) struct Order {
    id: Id,
    /// With what each is called in the settings.
    rects: Vec<(String, Rect)>,
}

impl Order {
    /// `place` is different for everything that can be on screen at once.
    pub fn new(place: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: Id::unique(("move", place)),
            rects: vec![],
        }
    }

    /// Call for each one, in order.
    pub fn add(&mut self, key: &str, rect: Rect) {
        self.rects.push((key.to_owned(), rect));
    }

    /// The grip of the one at `at` of `count`. Returns where the keyboard moves it.
    fn grip(
        &self,
        ui: &mut Ui,
        rect: Rect,
        (key, name): (&str, &str),
        (at, count): (usize, usize),
    ) -> Option<usize> {
        let id = self.id.with(key);
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        let mut sense = Sense::click_and_drag();
        // In a menu these keys go from line to line. Stopping here, the next
        // press would move something.
        if (up || down) && !ui.memory(|memory| memory.has_focus(id)) {
            sense -= Sense::FOCUSABLE;
        }
        let grip = ui.interact(rect, id, sense);
        let spoken = format!("Move {name}, {} of {count}", at + 1);
        grip.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
        let color = if grip.hovered() || grip.dragged() || grip.has_focus() {
            theme::TEXT
        } else {
            theme::WEAK_TEXT
        };
        for x in [-3.5, 3.5] {
            for y in [-6.0, 0.0, 6.0] {
                let dot = rect.center() + vec2(x, y);
                ui.painter().circle_filled(dot, 1.8, color);
            }
        }
        widgets::focus_ring(ui, &grip);
        if grip.clicked() {
            grip.request_focus();
        }
        let mut to = at;
        if grip.has_focus() {
            let filter = EventFilter {
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            to = match (up, down) {
                (true, false) => at.saturating_sub(1),
                (false, true) => (at + 1).min(count - 1),
                _ => at,
            };
            if to != at {
                widgets::scroll_to_focus_again(ui);
            }
        }
        if grip.dragged() {
            ui.set_cursor_icon(CursorIcon::Grabbing);
        } else {
            grip.on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Drag to move, or use the up and down keys");
        }
        (to != at).then_some(to)
    }

    /// Call after the last one: shows where the dragged one would go. Returns
    /// it with its new place when it is let go.
    fn finish(&self, ui: &mut Ui) -> Option<(&str, usize)> {
        let ctx = ui.ctx().clone();
        let id = |key: &str| self.id.with(key);
        let held = |id| ctx.is_being_dragged(id) || ctx.drag_stopped_id() == Some(id);
        let from = self.rects.iter().position(|(key, _)| held(id(key)))?;
        let pointer = ui.input(|i| i.pointer.interact_pos())?;
        let rects: Vec<_> = self.rects.iter().map(|(_, rect)| *rect).collect();
        let to = target(&rects, from, pointer.y);
        let key = &self.rects[from].0;
        if ctx.drag_stopped_id() == Some(id(key)) {
            // Escape stops a drag too, and then nothing moves.
            let is_let_go = ui.input(|i| i.pointer.any_released());
            return is_let_go.then_some((key, to));
        }
        let dragged = rects[from];
        let edge = Stroke::new(2.0, theme::BRIGHT_GOLD);
        ui.painter()
            .rect_stroke(dragged, 0.0, edge, StrokeKind::Inside);
        if to != from {
            let there = rects[to];
            // In the middle of the space between two.
            let space = (rects[1].top() - rects[0].bottom()).max(0.0) / 2.0;
            let y = if to < from {
                there.top() - space
            } else {
                there.bottom() + space
            };
            let line = Stroke::new(4.0, theme::BRIGHT_GOLD);
            ui.painter().hline(there.x_range(), y, line);
        }
        let near = pos2(dragged.center().x, pointer.y);
        ui.scroll_to_rect(
            Rect::from_center_size(near, vec2(0.0, NEAR_EDGE * 2.0)),
            None,
        );
        // Scrolling goes on while the mouse stays still.
        ctx.request_repaint();
        None
    }
}

/// Where the one at `from` goes when it is let go at height `y`.
fn target(rects: &[Rect], from: usize, y: f32) -> usize {
    let above = |(n, rect): &(usize, &Rect)| *n != from && rect.center().y < y;
    rects.iter().enumerate().filter(above).count()
}

/// Returns whether that changed anything.
fn move_to<T>(all: &mut Vec<T>, is_it: impl Fn(&T) -> bool, to: usize) -> bool {
    let Some(from) = all.iter().position(is_it) else {
        return false;
    };
    // The list can have become shorter during a drag.
    let to = to.min(all.len() - 1);
    let it = all.remove(from);
    all.insert(to, it);
    from != to
}

impl LodestoneApp {
    /// Whether the accounts have a grip.
    pub(super) fn accounts_move(&self) -> bool {
        self.prefs.show_dots && self.accounts.len() > 1
    }

    /// Whether the characters of this account have a grip.
    pub(super) fn characters_move(&self, account: &AccountEntry) -> bool {
        self.prefs.show_dots && !account.needs_sign_in && account.characters.len() > 1
    }

    /// The grip of one account.
    pub(super) fn grip(&mut self, ui: &mut Ui, order: &Order, rect: Rect, account: &AccountEntry) {
        let Some(at) = self.accounts.iter().position(|a| a.sub == account.sub) else {
            return;
        };
        let count = self.accounts.len();
        if !self.accounts_move() {
            return;
        }
        let this = (account.sub.as_str(), account.nickname.as_str());
        if let Some(to) = order.grip(ui, rect, this, (at, count)) {
            self.move_account(&account.sub, to);
        }
    }

    /// Call after the last account.
    pub(super) fn finish_order(&mut self, ui: &mut Ui, order: &Order) {
        if let Some((sub, to)) = order.finish(ui) {
            self.move_account(sub, to);
        }
    }

    /// The grip of the character at `at` of an account.
    pub(super) fn character_grip(
        &mut self,
        ui: &mut Ui,
        order: &Order,
        rect: Rect,
        account: &AccountEntry,
        at: usize,
    ) {
        let character = &account.characters[at];
        let this = (character.account_id.as_str(), character.name());
        let count = account.characters.len();
        if let Some(to) = order.grip(ui, rect, this, (at, count)) {
            self.move_character(&account.sub, &character.account_id, to);
        }
    }

    /// Call after the last character of an account.
    pub(super) fn finish_characters(&mut self, ui: &mut Ui, order: &Order, sub: &str) {
        if let Some((character_id, to)) = order.finish(ui) {
            self.move_character(sub, character_id, to);
        }
    }

    /// The grip of a client in the settings of the simple view.
    pub(super) fn client_grip(&mut self, ui: &mut Ui, order: &Order, rect: Rect, at: usize) {
        let all = self.prefs.clients_in_order();
        let name = all[at].name();
        if let Some(to) = order.grip(ui, rect, (name, name), (at, all.len())) {
            self.move_client(name, to);
        }
    }

    /// Call after the last client.
    pub(super) fn finish_clients(&mut self, ui: &mut Ui, order: &Order) {
        if let Some((name, to)) = order.finish(ui) {
            self.move_client(name, to);
        }
    }

    fn move_client(&mut self, name: &str, to: usize) {
        let mut all = self.prefs.clients_in_order();
        if move_to(&mut all, |c| c.name() == name, to) {
            self.prefs.button_order = all;
            self.save_preferences();
        }
    }

    fn move_account(&mut self, sub: &str, to: usize) {
        self.keep_choices();
        if move_to(&mut self.accounts, |a| a.sub == sub, to) {
            self.prefs.account_order = self.accounts.iter().map(|a| a.sub.clone()).collect();
            self.save_preferences();
        }
    }

    fn move_character(&mut self, sub: &str, character_id: &str, to: usize) {
        self.keep_choices();
        let Some(account) = self.accounts.iter_mut().find(|a| a.sub == sub) else {
            return;
        };
        let all = &mut account.characters;
        if move_to(all, |c| c.account_id == character_id, to) {
            let order = all.iter().map(|c| c.account_id.clone()).collect();
            self.prefs.character_order.insert(sub.to_owned(), order);
            self.save_preferences();
        }
    }

    /// In the order the user gave them. New ones come last.
    pub(super) fn sort_accounts(&mut self) {
        let place = |order: &[String], key: &str| {
            let at = order.iter().position(|one| one == key);
            at.unwrap_or(usize::MAX)
        };
        let prefs = &self.prefs;
        self.accounts
            .sort_by_key(|a| place(&prefs.account_order, &a.sub));
        for account in &mut self.accounts {
            if let Some(order) = prefs.character_order.get(&account.sub) {
                let key = |c: &Character| place(order, &c.account_id);
                account.characters.sort_by_key(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_past_an_account_at_its_middle() {
        let row = |top: f32| Rect::from_min_size(pos2(0.0, top), vec2(100.0, 40.0));
        let rects = [row(0.0), row(40.0), row(80.0)];
        for (from, y, to) in [
            (0, -50.0, 0),
            (0, 59.0, 0),
            (0, 61.0, 1),
            (0, 500.0, 2),
            (2, 61.0, 2),
            (2, 59.0, 1),
            (2, 19.0, 0),
            (1, 60.0, 1),
        ] {
            assert_eq!(target(&rects, from, y), to, "{from} at {y}");
        }
    }
}
