//! Messages float at the bottom, so nothing moves for them.

use eframe::egui::accesskit::{Live, Role};
use eframe::egui::{self, Align2, Area, Color32, Order, Rect, WidgetInfo, vec2};

use super::app::{LodestoneApp, Task};
use super::{theme, widgets};

impl LodestoneApp {
    pub(super) fn messages(&mut self, ctx: &egui::Context) {
        if let Some(message) = &mut self.message
            && !message.is_error
        {
            let left = Self::message_seconds(ctx, message);
            if left <= 0.0 {
                self.message = None;
            } else {
                ctx.request_repaint_after_secs(left as f32);
            }
        }
        // Launches and updates show their progress where they were started.
        let busy = self.task == Some(Task::Other) && !self.busy_text.is_empty();
        let (text, is_error) = match &self.message {
            Some(message) => (message.text.clone(), message.is_error),
            None if busy => (self.busy_text.clone(), false),
            None => return,
        };
        let is_busy = busy && self.message.is_none();
        let mut close = false;
        Area::new(egui::Id::unique("message"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .show(ctx, |ui| {
                let shadow = ui.visuals().popup_shadow;
                let frame = widgets::plate().inner_margin(egui::Margin::symmetric(18, 10));
                frame.shadow(shadow).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(28.0);
                        if is_busy {
                            ui.add(egui::Spinner::new().color(theme::now().gold));
                        }
                        let color = if is_error {
                            theme::now().error
                        } else {
                            theme::now().text
                        };
                        let room = (ctx.content_rect().width() - 140.0).min(620.0);
                        let font = theme::regular(16.0);
                        let galley = ui.painter().layout(text.clone(), font, color, room);
                        let (rect, label) =
                            ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                        ui.painter().galley(rect.min, galley, color);
                        label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
                        let live = if is_error {
                            Live::Assertive
                        } else {
                            Live::Polite
                        };
                        widgets::announce(&label, live);
                        if !is_busy {
                            let size = vec2(28.0, 28.0);
                            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            let target = Rect::from_center_size(rect.center(), vec2(40.0, 40.0));
                            let shut = widgets::area(ui, target, "close", "Close message");
                            let color = if shut.hovered() {
                                Color32::WHITE
                            } else {
                                theme::now().gold
                            };
                            widgets::cross(ui.painter(), rect.center(), color);
                            widgets::focus_ring(ui, &shut);
                            close = shut.clicked();
                        }
                    });
                });
            });
        if close {
            self.message = None;
        }
    }
}
