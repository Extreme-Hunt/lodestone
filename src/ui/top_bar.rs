//! The bar at the top: tabs, accounts and settings. Below it, what Jagex says
//! about maintenance, and whether there is a newer Lodestone.

use std::f32::consts::TAU;
use std::time::SystemTime;

use eframe::egui::accesskit::{Live, Role};
use eframe::egui::epaint::StrokeKind;
use eframe::egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, FontId, Popup, PopupCloseBehavior, Pos2, Rect, Shape, Stroke, pos2, vec2,
};

use super::app::{Dialog, LodestoneApp, Task};
use super::{surface, theme, widgets};
use crate::controller::Command;
use crate::feeds::Game;

pub const HEIGHT: f32 = 79.0;
/// The line at the bottom.
const EDGE: f32 = 3.0;

impl LodestoneApp {
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, bar: Rect) {
        let wide = bar.width() > 860.0;
        let inside = bar.with_max_y(bar.bottom() - EDGE);
        surface::bar(ui.painter(), inside);

        let mut x = bar.left() + 20.0;
        cube(ui.painter(), pos2(x + 17.0, inside.center().y), 0.347);
        x += 42.0;
        let simple = self.prefs.simple_view;
        if wide || simple {
            let at = pos2(x, inside.center().y);
            let brand = theme::bold(18.0);
            let text = ui.painter().text(
                at,
                Align2::LEFT_CENTER,
                "Lodestone",
                brand,
                theme::now().gold,
            );
            x = text.right() + 26.0;
        }
        let padding = if wide { 20.0 } else { 14.0 };
        if !simple {
            for game in Game::ALL {
                x = self.tab(ui, inside, x, padding, game);
            }
        }
        self.gear(ui, inside);
        let left = self.accounts_button(ui, inside);
        self.view_button(ui, inside, left, wide || simple);
        let edge = bar.with_min_y(bar.bottom() - EDGE);
        ui.painter().rect_filled(edge, 0.0, theme::now().frame);
    }

    /// On the edge, the stone between two compass needles: a lodestone is what
    /// the first compasses were made with. They hang over what is below the
    /// bar. With a banner the symbol is in the stone. It is smaller when a
    /// notice is right below it.
    pub(super) fn ornament(&mut self, ui: &egui::Ui, bar: Rect, has_room: bool) {
        let center = bar.with_min_y(bar.bottom() - EDGE).center();
        let size = if has_room { 24.0 } else { 13.5 };
        self.stone(ui.painter(), center, size, 1.0);
    }

    /// `scale` is for the needles.
    pub(super) fn stone(&mut self, painter: &egui::Painter, center: Pos2, size: f32, scale: f32) {
        let shape = |points: Vec<Pos2>, color, stroke| {
            painter.add(Shape::convex_polygon(points, color, stroke));
        };
        for side in [-1.0, 1.0] {
            for (half, color) in [-4.5, 4.5].into_iter().zip(theme::now().needle) {
                // From under the frame.
                let needle = [(-2.7, 0.0), (7.0, half), (72.5, 0.0)];
                let needle =
                    needle.map(|(x, y)| center + vec2((size + x * scale) * side, y * scale));
                shape(needle.to_vec(), color, Stroke::NONE);
            }
        }
        let corner = |n: i32| center + size * egui::Vec2::angled((n as f32 + 0.5) * TAU / 6.0);
        let corners = (0..6).map(corner).collect();
        let frame = Stroke::new(1.8 * scale.sqrt(), theme::now().needle[0]);
        let Some(god) = self.prefs.god else {
            shape(corners, Color32::from_gray(0x1B), frame);
            return cube(painter, center, size / 67.5);
        };
        let cloth = theme::hex(god.colors().cloth);
        shape(corners, theme::mix(cloth, Color32::BLACK, 0.45), frame);
        let space = Rect::from_center_size(center, egui::Vec2::splat(size * 1.25));
        self.god_in_stone(painter, space, god);
    }

    /// Returns where the next one starts.
    fn tab(&mut self, ui: &mut egui::Ui, bar: Rect, x: f32, padding: f32, game: Game) -> f32 {
        let is_open = self.prefs.game == game;
        let font = theme::semibold(17.0);
        let text = widgets::lines(ui, game.name(), font, theme::now().text, f32::INFINITY, 1);
        let width = text.size().x + padding * 2.0;
        let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        let tab = widgets::area(ui, rect, ("tab", game), game.name());
        widgets::chosen(&tab, Role::Tab, is_open);
        let color = if is_open || tab.hovered() {
            Color32::WHITE
        } else {
            theme::now().soft_text
        };
        surface::tab(ui.painter(), rect, is_open, tab.hovered());
        let at = rect.center() - text.size() / 2.0;
        ui.painter()
            .galley_with_override_text_color(at, text, color);
        if tab.has_focus() {
            let ring = rect.shrink(3.0);
            let stroke = Stroke::new(3.0, Color32::WHITE);
            ui.painter()
                .rect_stroke(ring, 3.0, stroke, StrokeKind::Middle);
        }
        if tab.clicked() && !is_open {
            // A menu that a screen reader opened stays open otherwise.
            Popup::close_all(ui.ctx());
            self.prefs.game = game;
            self.save_preferences();
        }
        rect.right()
    }

    fn gear(&mut self, ui: &mut egui::Ui, bar: Rect) {
        let center = pos2(bar.right() - 42.0, bar.center().y);
        let rect = Rect::from_center_size(center, vec2(44.0, 44.0));
        let gear = widgets::area(ui, rect, "gear", "Settings").on_hover_text("Settings");
        paint_gear(ui.painter(), center, link_color(&gear));
        widgets::focus_ring(ui, &gear);
        if gear.clicked() {
            self.open_dialog(Dialog::Settings(self.settings_page), &gear, gear.id);
        }
    }

    /// Between Home and Quick launch. Only a picture where the tabs
    /// need the room.
    fn view_button(&mut self, ui: &mut egui::Ui, bar: Rect, right: f32, with_text: bool) {
        let name = if self.prefs.simple_view {
            "Home"
        } else {
            "Quick launch"
        };
        let font = theme::semibold(16.0);
        let text = widgets::lines(ui, name, font, theme::now().link, f32::INFINITY, 1);
        let width = if with_text {
            text.size().x + 48.0
        } else {
            44.0
        };
        let corner = pos2(right - width, bar.center().y - 22.0);
        let rect = Rect::from_min_size(corner, vec2(width, 44.0));
        let mut button = widgets::area(ui, rect, "view", name);
        if !with_text {
            button = button.on_hover_text(name);
        }
        let color = link_color(&button);
        let paint = if self.prefs.simple_view {
            paint_house
        } else {
            paint_list
        };
        paint(ui.painter(), rect.left_center() + vec2(22.0, 0.0), color);
        if with_text {
            let at = pos2(rect.left() + 38.0, rect.center().y - text.size().y / 2.0);
            ui.painter()
                .galley_with_override_text_color(at, text, color);
        }
        widgets::focus_ring(ui, &button);
        if button.clicked() {
            self.switch_view(ui.ctx());
        }
    }

    /// Returns its left side.
    fn accounts_button(&mut self, ui: &mut egui::Ui, bar: Rect) -> f32 {
        let font = theme::semibold(16.0);
        let text = widgets::lines(ui, "Accounts", font, theme::now().link, f32::INFINITY, 1);
        let size = vec2(text.size().x + 42.0, 44.0);
        let right = bar.right() - 70.0;
        let rect = Rect::from_min_size(pos2(right - size.x, bar.center().y - 22.0), size);
        let button = widgets::area(ui, rect, "accounts", "Accounts");
        let color = link_color(&button);
        let at = pos2(rect.left() + 10.0, rect.center().y - text.size().y / 2.0);
        ui.painter()
            .galley_with_override_text_color(at, text, color);
        let arrow = pos2(rect.right() - 14.0, rect.center().y);
        widgets::chevron(ui.painter(), arrow, color);
        widgets::focus_ring(ui, &button);

        widgets::opens_menu(&button);
        // The rows close it themselves.
        let menu = Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        menu.width(320.0).show(|ui| {
            ui.set_width(320.0);
            let room = ui.ctx().content_rect().height() - HEIGHT - 60.0;
            egui::ScrollArea::vertical()
                .max_height(room)
                .show(ui, |ui| {
                    for account in self.accounts.clone() {
                        let right = if account.needs_sign_in {
                            ("Sign-in needed", theme::now().warn)
                        } else {
                            ("Manage", theme::now().weak_text)
                        };
                        let row = widgets::menu_row(ui, &account.nickname, Some(right));
                        widgets::role(&row, Role::MenuItem);
                        let row = row.accessible_name(format!("{}: {}", account.nickname, right.0));
                        if row.clicked() {
                            let dialog = Dialog::Account {
                                sub: account.sub.clone(),
                                removing: false,
                            };
                            self.open_dialog(dialog, &row, button.id);
                        }
                    }
                    if !self.accounts.is_empty() {
                        ui.separator();
                    }
                    widgets::only_when(ui, self.can_act(), |ui| {
                        let add = widgets::menu_row(ui, "Add Jagex account", None);
                        widgets::role(&add, Role::MenuItem);
                        if add.clicked() {
                            self.send(Task::Other, Command::AddAccount);
                        }
                    });
                });
        });
        widgets::back_from_menu(&button);
        rect.left()
    }

    /// Returns its height.
    pub(super) fn notice_bar(&mut self, ui: &mut egui::Ui, below: Rect) -> f32 {
        let notices = self.notices();
        if notices.is_empty() {
            return 0.0;
        }
        let format = |font: FontId, color| TextFormat {
            valign: egui::Align::BOTTOM,
            ..TextFormat::simple(font, color)
        };
        // The cross is at the right.
        let width = below.width() - 92.0;
        let lines: Vec<_> = notices
            .iter()
            .map(|(game, message)| {
                let mut job = LayoutJob {
                    wrap: TextWrapping {
                        max_width: width,
                        max_rows: if self.long_notice == Some(*game) {
                            usize::MAX
                        } else {
                            3
                        },
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let name = format!("{}  ", game.name());
                job.append(&name, 0.0, format(theme::bold(16.0), theme::now().title));
                let text = Color32::from_rgb(0xFF, 0xF3, 0xDF);
                job.append(message, 0.0, format(theme::regular(16.0), text));
                ui.painter().layout_job(job)
            })
            .collect();
        // Room for the ornament above.
        let mut at = below.min + vec2(28.0, 23.0);
        // High enough for its own cross.
        let row = |line: &egui::Galley| line.size().y.max(24.0);
        let height = 38.0 + lines.iter().map(|line| row(line)).sum::<f32>();
        let mut closed = None;
        let bar = Rect::from_min_size(below.min, vec2(below.width(), height));
        ui.painter().rect_filled(bar, 0.0, theme::now().notice);
        let edge = bar.with_min_y(bar.bottom() - 2.0);
        ui.painter().rect_filled(edge, 0.0, theme::now().frame);
        for ((game, message), line) in notices.iter().zip(lines) {
            let rect = Rect::from_min_size(at, vec2(width, row(&line)));
            let id = ui.scope_id().with(("notice", game));
            let is_long = line.elided || self.long_notice == Some(*game);
            let sense = if is_long {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let label = ui.interact(rect, id, sense);
            let spoken = format!("{}: {message}", game.name());
            label.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, &spoken));
            widgets::announce(&label, Live::Polite);
            if is_long {
                widgets::focus_ring(ui, &label);
                let label = label.on_hover_cursor(egui::CursorIcon::PointingHand);
                if label.clicked() {
                    self.long_notice = line.elided.then_some(*game);
                }
            }
            let top = rect.center().y - line.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(at.x, top), line, theme::now().text);
            at.y = rect.bottom();

            let center = egui::pos2(below.right() - 36.0, rect.center().y);
            // Not into the row of the next game.
            let high = if notices.len() == 1 {
                widgets::ROW
            } else {
                rect.height().min(widgets::ROW)
            };
            let size = vec2(widgets::ROW, high);
            let target = Rect::from_center_size(center, size);
            let name = format!("Close {} notice", game.name());
            let shut = widgets::area(ui, target, ("close notice", game), &name);
            widgets::cross(ui.painter(), center, link_color(&shut));
            widgets::focus_ring(ui, &shut);
            if shut.clicked() {
                closed = Some(*game);
            }
        }
        if let Some(game) = closed
            && let Some(mark) = self
                .notices
                .get(&game)
                .and_then(|n| n.mark(SystemTime::now()))
        {
            self.prefs.closed_notices.insert(game, mark);
            self.save_preferences();
        }
        height
    }

    /// Calmer than maintenance: nothing has to happen now. Returns its height.
    pub(super) fn update_bar(&mut self, ui: &mut egui::Ui, below: Rect, is_first: bool) -> f32 {
        let Some(version) = self.update() else {
            return 0.0;
        };
        // Room for the ornament above.
        let above = if is_first { 13.0 } else { 6.0 };
        let bar = below.with_max_y(below.top() + above + widgets::ROW + 8.0);
        ui.painter().rect_filled(bar, 0.0, theme::now().card);
        let edge = bar.with_min_y(bar.bottom() - 2.0);
        ui.painter().rect_filled(edge, 0.0, theme::now().frame);
        let middle = bar.top() + above + widgets::ROW / 2.0;
        let row = Rect::from_center_size(
            pos2(bar.center().x, middle),
            vec2(bar.width() - 56.0, widgets::ROW),
        );

        let text = self.update_text(version);
        // The buttons first: the text gets what is left.
        let mut buttons = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("update buttons")
                .max_rect(row.with_max_x(row.right() - 40.0))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        // An outline: Play stays the main one.
        self.update_buttons(&mut buttons, version);
        let words = row.with_max_x(buttons.min_rect().left() - 16.0);
        let label = ui.interact(words, ui.scope_id().with("update"), egui::Sense::hover());
        label.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, &text));
        widgets::announce(&label, Live::Polite);
        let font = theme::semibold(16.0);
        widgets::line_in(ui, words, egui::Align::Min, &text, font, theme::now().text);

        if self.updating.is_some() {
            return bar.height();
        }
        let center = pos2(below.right() - 36.0, middle);
        let target = Rect::from_center_size(center, egui::Vec2::splat(widgets::ROW));
        let shut = widgets::area(ui, target, "close update", "Close update notice");
        widgets::cross(ui.painter(), center, link_color(&shut));
        widgets::focus_ring(ui, &shut);
        if shut.clicked() {
            self.prefs.closed_update = Some(version.to_string());
            self.save_preferences();
        }
        bar.height()
    }
}

fn link_color(response: &egui::Response) -> Color32 {
    if response.hovered() {
        Color32::WHITE
    } else {
        theme::now().link
    }
}

/// Three lines with a dot in front.
fn paint_list(painter: &egui::Painter, center: Pos2, color: Color32) {
    for y in [-6.0, 0.0, 6.0] {
        painter.circle_filled(center + vec2(-7.0, y), 1.6, color);
        let line = [center + vec2(-3.0, y), center + vec2(8.0, y)];
        painter.line_segment(line, Stroke::new(2.0, color));
    }
}

fn paint_house(painter: &egui::Painter, center: Pos2, color: Color32) {
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| center + vec2(x, y)).collect();
        painter.add(Shape::line(points, Stroke::new(2.0, color)));
    };
    line(&[(-9.0, 0.0), (0.0, -8.0), (9.0, 0.0)]);
    line(&[(-6.0, -1.5), (-6.0, 7.0), (6.0, 7.0), (6.0, -1.5)]);
    line(&[(0.0, 7.0), (0.0, 2.0)]);
}

fn paint_gear(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.circle_stroke(center, 5.5, Stroke::new(3.5, color));
    let stroke = Stroke::new(3.5, color);
    for n in 0..8 {
        let out = egui::Vec2::angled(n as f32 * TAU / 8.0);
        painter.line_segment([center + out * 6.5, center + out * 11.0], stroke);
    }
}

/// The app icon's stone.
pub(super) fn cube(painter: &egui::Painter, center: Pos2, scale: f32) {
    let at = |(x, y): (f32, f32)| center + (vec2(x, y) - vec2(100.0, 91.0)) * scale;
    for (points, color) in [
        ([(100.0, 46.0), (64.0, 68.0), (100.0, 92.0)], 0xE6C877),
        ([(100.0, 46.0), (136.0, 68.0), (100.0, 92.0)], 0xC8A24A),
        ([(136.0, 68.0), (136.0, 112.0), (100.0, 92.0)], 0x9C7C32),
        ([(136.0, 112.0), (100.0, 136.0), (100.0, 92.0)], 0x6E5420),
        ([(100.0, 136.0), (64.0, 112.0), (100.0, 92.0)], 0x86682A),
        ([(64.0, 112.0), (64.0, 68.0), (100.0, 92.0)], 0xD2B05A),
    ] {
        let points = points.map(at).to_vec();
        painter.add(Shape::convex_polygon(
            points,
            theme::hex(color),
            Stroke::NONE,
        ));
    }
}
