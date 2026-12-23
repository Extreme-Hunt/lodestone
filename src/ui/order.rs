//! Moving accounts up and down: a grip to drag, or to move with the up and
//! down keys. The simple view and the Accounts menu both have it.

use eframe::egui::accesskit::Role;
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    CursorIcon, EventFilter, Id, Key, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};

use super::app::LodestoneApp;
use super::{theme, widgets};
use crate::settings::AccountEntry;

/// How close to the edge of a list a drag makes it scroll.
const NEAR_EDGE: f32 = 40.0;

/// The accounts as they are on screen, from top to bottom.
pub(super) struct Order {
    /// Both places can be open at once.
    place: &'static str,
    rects: Vec<Rect>,
}

impl Order {
    pub fn new(place: &'static str) -> Self {
        Self {
            place,
            rects: vec![],
        }
    }

    /// Call for each account, in order.
    pub fn add(&mut self, rect: Rect) {
        self.rects.push(rect);
    }

    fn id(&self, sub: &str) -> Id {
        Id::unique(("move account", self.place, sub))
    }
}

/// Where the one at `from` goes when it is let go at height `y`.
fn target(rects: &[Rect], from: usize, y: f32) -> usize {
    let above = |(n, rect): &(usize, &Rect)| *n != from && rect.center().y < y;
    rects.iter().enumerate().filter(above).count()
}

impl LodestoneApp {
    /// The grip of one account.
    pub(super) fn grip(&mut self, ui: &mut Ui, order: &Order, rect: Rect, account: &AccountEntry) {
        let Some(at) = self.accounts.iter().position(|a| a.sub == account.sub) else {
            return;
        };
        let count = self.accounts.len();
        if count < 2 {
            return;
        }
        let id = order.id(&account.sub);
        let grip = ui.interact(rect, id, Sense::click_and_drag());
        let name = format!("Move {}, {} of {count}", account.nickname, at + 1);
        grip.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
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
        if grip.has_focus() {
            let filter = EventFilter {
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            let (up, down) =
                ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
            let to = match (up, down) {
                (true, false) => at.saturating_sub(1),
                (false, true) => (at + 1).min(count - 1),
                _ => at,
            };
            if to != at {
                self.move_account(&account.sub, to);
                widgets::scroll_to_focus_again(ui);
            }
        }
        if grip.dragged() {
            ui.set_cursor_icon(CursorIcon::Grabbing);
        } else {
            grip.on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Drag to move, or use the up and down keys");
        }
    }

    /// Call after the last account: shows where the dragged one would go, and
    /// moves it there when it is let go.
    pub(super) fn finish_order(&mut self, ui: &mut Ui, order: &Order) {
        // The list can change during a drag.
        if order.rects.len() != self.accounts.len() {
            return;
        }
        let ctx = ui.ctx().clone();
        let held = |id| ctx.is_being_dragged(id) || ctx.drag_stopped_id() == Some(id);
        let Some(from) = self.accounts.iter().position(|a| held(order.id(&a.sub))) else {
            return;
        };
        let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let to = target(&order.rects, from, pointer.y);
        let sub = self.accounts[from].sub.clone();
        if ctx.drag_stopped_id() == Some(order.id(&sub)) {
            // Escape stops a drag too, and then nothing moves.
            if ui.input(|i| i.pointer.any_released()) {
                self.move_account(&sub, to);
            }
            return;
        }
        let dragged = order.rects[from];
        let edge = Stroke::new(2.0, theme::BRIGHT_GOLD);
        ui.painter()
            .rect_stroke(dragged, 0.0, edge, StrokeKind::Inside);
        if to != from {
            let there = order.rects[to];
            let y = if to < from {
                there.top() - 4.0
            } else {
                there.bottom() + 4.0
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
    }

    fn move_account(&mut self, sub: &str, to: usize) {
        let Some(from) = self.accounts.iter().position(|a| a.sub == sub) else {
            return;
        };
        if from == to {
            return;
        }
        let account = self.accounts.remove(from);
        self.accounts.insert(to, account);
        self.prefs.account_order = self.accounts.iter().map(|a| a.sub.clone()).collect();
        self.save_preferences();
    }

    /// In the order the user gave them. New ones come last.
    pub(super) fn sort_accounts(&mut self) {
        let order = &self.prefs.account_order;
        self.accounts.sort_by_key(|a| {
            order
                .iter()
                .position(|sub| *sub == a.sub)
                .unwrap_or(usize::MAX)
        });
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
