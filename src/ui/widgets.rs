//! The parts the window is made of. Each tells screen readers what it is and
//! shows when the keyboard is on it.

use std::sync::Arc;

use eframe::egui::accesskit::{Action, Live, Role, Toggled};
use eframe::egui::epaint::text::{LayoutJob, TextWrapping};
use eframe::egui::epaint::{Mesh, StrokeKind};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Galley, Id, Popup, Pos2, Rect, Response, Sense,
    Stroke, TextureHandle, Ui, UiBuilder, UiStackInfo, Vec2, WidgetInfo, pos2, vec2,
};

use super::surface::{self, Kind};
use super::theme;

/// The smallest thing to click.
pub const ROW: f32 = 40.0;

/// Something to click at a fixed place.
pub fn area(ui: &mut Ui, rect: Rect, key: impl egui::AsIdSalt, name: &str) -> Response {
    area_when(ui, true, rect, key, name)
}

/// The same, but maybe not now.
pub fn area_when(
    ui: &mut Ui,
    works: bool,
    rect: Rect,
    key: impl egui::AsIdSalt,
    name: &str,
) -> Response {
    let id = ui.make_persistent_id(key);
    let response = ui.interact(rect, id, clicks(works));
    describe(&response, Role::Button, works, name);
    if works {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

fn describe(response: &Response, kind: Role, works: bool, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, works, name));
}

const UNAVAILABLE: &str = "unavailable";

/// Buttons in `content` can only be used when `works`. Not egui's own way of
/// disabling: that takes the keyboard away from a button that was just used,
/// and whoever has no mouse would start at the top of the window again.
pub fn only_when<R>(ui: &mut Ui, works: bool, content: impl FnOnce(&mut Ui) -> R) -> R {
    let mut about = UiStackInfo::default();
    if !works {
        about = about.with_tag(UNAVAILABLE);
    }
    let place = UiBuilder::new().ui_stack_info(about);
    ui.scope_builder(place, content).inner
}

pub fn is_available(ui: &Ui) -> bool {
    let is_unavailable = |part: &egui::UiStack| part.tags().contains(UNAVAILABLE);
    !ui.stack().iter().any(is_unavailable)
}

/// For something that is clicked, but maybe not now.
pub fn clicks(works: bool) -> Sense {
    if works {
        Sense::click()
    } else {
        Sense::focusable_noninteractive()
    }
}

/// Call after showing the menu of `button`: the keyboard goes back there when
/// the menu closes.
pub fn back_from_menu(button: &Response) {
    let ctx = &button.ctx;
    let menu = Popup::default_response_id(button);
    let used_keys = Id::unique(("menu with the keyboard", menu));
    // Escape takes the keyboard away before the menu closes.
    let did_use_keys = ctx.data_mut(|data| data.remove_temp::<bool>(used_keys));
    if Popup::is_id_open(ctx, menu) {
        let uses_keys = ctx.memory(|memory| memory.focused().is_some());
        ctx.data_mut(|data| data.insert_temp(used_keys, uses_keys));
    } else if did_use_keys == Some(true) {
        button.request_focus();
    }
}

pub fn role(response: &Response, role: Role) {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_role(role));
}

/// One of a group of which one is chosen.
pub fn chosen(response: &Response, kind: Role, is_chosen: bool) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(kind);
        if kind == Role::Tab {
            node.set_selected(is_chosen);
        } else {
            node.set_toggled(Toggled::from(is_chosen));
        }
    });
}

/// Tells screen readers whether this button's menu is open, and lets them
/// open and close it: they don't send a click for that.
pub fn opens_menu(response: &Response) {
    let ctx = &response.ctx;
    let menu = Popup::default_response_id(response);
    let is_open = Popup::is_id_open(ctx, menu);
    ctx.accesskit_node_builder(response.id, |node| {
        node.set_expanded(is_open);
        node.add_action(Action::Expand);
        node.add_action(Action::Collapse);
    });
    let ask = if is_open {
        Action::Collapse
    } else {
        Action::Expand
    };
    if response.enabled() && ctx.input(|i| i.has_accesskit_action_request(response.id, ask)) {
        Popup::toggle_id(ctx, menu);
    }
}

/// Screen readers read out what changes here.
pub fn announce(response: &Response, live: Live) {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_live(live));
}

/// A white outline when the keyboard is on it. Call after painting.
/// Also scrolls to it.
pub fn focus_ring(ui: &Ui, response: &Response) {
    if response.has_focus() {
        // `gained_focus` misses the arrow keys.
        let last = last_focus();
        let before = ui.data_mut(|data| {
            let before = data.get_temp::<Id>(last);
            data.insert_temp(last, response.id);
            before
        });
        if response.gained_focus() || before != Some(response.id) {
            response.scroll_to_me(None);
        }
        let stroke = Stroke::new(3.0, Color32::WHITE);
        ui.painter()
            .rect_stroke(response.rect, 3.0, stroke, StrokeKind::Middle);
    }
}

fn last_focus() -> Id {
    Id::unique("last focus")
}

/// For when what the keyboard is on moves.
pub fn scroll_to_focus_again(ui: &Ui) {
    ui.data_mut(|data| data.remove::<Id>(last_focus()));
}

pub fn gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    for (corner, color) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Fills `rect` and cuts off what doesn't fit, from the middle.
pub fn cover(painter: &egui::Painter, rect: Rect, picture: &TextureHandle) {
    painter.image(
        picture.id(),
        rect,
        cover_part(picture.resolution_vec2(), rect.size()),
        Color32::WHITE,
    );
}

/// The part of a picture that fills `space`, in 0 to 1.
pub fn cover_part(picture: Vec2, space: Vec2) -> Rect {
    if picture.min_elem() <= 0.0 || space.min_elem() <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    }
    let scale = (space / picture).max_elem();
    Rect::from_center_size(pos2(0.5, 0.5), space / (picture * scale))
}

/// Text in at most `rows` lines, ending in "…" when it is longer.
pub fn lines(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: rows,
        break_anywhere: false,
        ..Default::default()
    };
    ui.painter().layout_job(job)
}

/// Paints `text` in one line inside `rect`, vertically centred.
pub fn line_in(ui: &Ui, rect: Rect, align: egui::Align, text: &str, font: FontId, color: Color32) {
    let galley = lines(ui, text, font, color, rect.width(), 1);
    let x = align
        .align_size_within_range(galley.size().x, rect.x_range())
        .min;
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(x, y), galley, color);
}

/// A name that gets smaller before it is cut off. Few are so wide. Returns
/// whether all of it is there.
pub fn name_in(ui: &Ui, rect: Rect, name: &str, size: f32, color: Color32) -> bool {
    let whole = lines(ui, name, theme::regular(size), color, f32::INFINITY, 1);
    let fits = (rect.width() / whole.size().x.ceil().max(1.0)).clamp(0.7, 1.0);
    let font = theme::regular((size * fits).floor());
    line_in(ui, rect, egui::Align::Min, name, font.clone(), color);
    !lines(ui, name, font, color, rect.width(), 1).elided
}

pub fn chevron(painter: &egui::Painter, center: Pos2, color: Color32) {
    let points = vec![
        center + vec2(-4.0, -3.0),
        center + vec2(4.0, -3.0),
        center + vec2(0.0, 4.0),
    ];
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// An arrow to the upper right: opens outside Lodestone.
pub fn outward(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let (from, to) = (center + vec2(-4.0, 4.0), center + vec2(4.0, -4.0));
    painter.line_segment([from, to], stroke);
    painter.line_segment([to, to + vec2(-6.0, 0.0)], stroke);
    painter.line_segment([to, to + vec2(0.0, 6.0)], stroke);
}

pub fn tick(painter: &egui::Painter, center: Pos2, color: Color32) {
    let points = [vec2(-5.0, 0.0), vec2(-1.5, 4.0), vec2(5.5, -5.0)];
    let line = points.map(|p| center + p).to_vec();
    painter.add(egui::Shape::line(line, Stroke::new(2.0, color)));
}

pub fn cross(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    for end in [vec2(6.0, 6.0), vec2(6.0, -6.0)] {
        painter.line_segment([center - end, center + end], stroke);
    }
}

/// The small button for the main choice. `name` is what screen readers say when the text
/// alone isn't clear.
pub fn button(ui: &mut Ui, text: &str, name: &str) -> Response {
    small_button(ui, text, name, true, AROUND)
}

/// For the choice next to the main one.
pub fn quiet_button(ui: &mut Ui, text: &str, name: &str) -> Response {
    small_button(ui, text, name, false, AROUND)
}

/// Two small buttons from the right, closer around their texts when there is
/// little room: the main choice, and the other one.
pub fn two_buttons(ui: &mut Ui, main: &str, other: &str) -> (Response, Response) {
    let is_narrow = ui.available_width() < 250.0;
    let around = if is_narrow { 16.0 } else { AROUND };
    let main = small_button(ui, main, main, true, around);
    (main, small_button(ui, other, other, false, around))
}

/// Left and right of the text of a small button, together.
const AROUND: f32 = 32.0;

fn small_button(ui: &mut Ui, text: &str, name: &str, is_main: bool, around: f32) -> Response {
    let font = theme::semibold(16.0);
    let galley = lines(ui, text, font, theme::now().text, f32::INFINITY, 1);
    let size = vec2(galley.size().x + around, ROW);
    let works = is_available(ui);
    let (rect, response) = ui.allocate_exact_size(size, clicks(works));
    describe(&response, Role::Button, works, name);
    let kind = match (works, is_main) {
        (false, _) => Kind::Unavailable,
        (true, true) => Kind::Main,
        (true, false) => Kind::Other,
    };
    let painter = ui.painter();
    let color = surface::button(painter, rect, kind, response.hovered());
    let at = rect.center() - galley.size() / 2.0;
    painter.galley_with_override_text_color(at, galley, color);
    focus_ring(ui, &response);
    if works {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Text to click that opens something.
pub fn link(ui: &mut Ui, text: &str, name: &str) -> Response {
    let font = theme::regular(16.0);
    let galley = lines(ui, text, font, theme::now().link, f32::INFINITY, 1);
    let size = vec2(galley.size().x + 8.0, ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    describe(&response, Role::Link, true, name);
    let color = if response.hovered() {
        theme::now().text
    } else {
        theme::now().link
    };
    let at = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), rect);
    ui.painter()
        .galley_with_override_text_color(at.min, galley, color);
    if response.hovered() {
        let stroke = Stroke::new(1.0, color);
        ui.painter().hline(at.x_range(), at.bottom(), stroke);
    }
    focus_ring(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// One line in a menu, with something short on the right.
pub fn menu_row(ui: &mut Ui, text: &str, right: Option<(&str, Color32)>) -> Response {
    let works = is_available(ui);
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, clicks(works));
    describe(&response, Role::Button, works, text);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, theme::HOVER);
    }
    let mut inner = rect.shrink2(vec2(10.0, 0.0));
    if let Some((right, color)) = right {
        let galley = lines(ui, right, theme::regular(14.0), color, 140.0, 1);
        let at = pos2(
            inner.right() - galley.size().x,
            inner.center().y - galley.size().y / 2.0,
        );
        inner.max.x = at.x - 8.0;
        ui.painter().galley(at, galley, color);
    }
    let font = theme::regular(16.0);
    let color = if works {
        theme::now().text
    } else {
        theme::now().soft_text
    };
    line_in(ui, inner, egui::Align::Min, text, font, color);
    focus_ring(ui, &response);
    if response.clicked() {
        // Only a mouse click closes the menu by itself, not a screen reader's.
        ui.close();
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A line in a menu that is one of several choices.
pub fn menu_choice(ui: &mut Ui, text: &str, is_running: bool, is_chosen: bool) -> Response {
    let right = match (is_running, is_chosen) {
        // The spaces are for the tick.
        (true, true) => Some(("Running       ", theme::now().good)),
        (true, false) => Some(("Running", theme::now().good)),
        (false, true) => Some(("   ", theme::now().gold)),
        (false, false) => None,
    };
    let response = menu_row(ui, text, right);
    if is_running {
        let name = format!("{text}, running");
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    }
    chosen(&response, Role::MenuItemRadio, is_chosen);
    if is_chosen {
        let at = response.rect.right_center() - vec2(18.0, 0.0);
        tick(ui.painter(), at, theme::now().gold);
    }
    response
}

/// One of several choices below each other, each with what it means.
pub fn radio(ui: &mut Ui, on: bool, text: &str, detail: &str) -> Response {
    let width = ui.available_width();
    let now = theme::now();
    let room = width - 35.0;
    let name = lines(ui, text, theme::regular(16.0), now.text, room, 2);
    let detail = lines(ui, detail, theme::regular(14.0), now.weak_text, room, 2);
    let height = name.size().y + detail.size().y;
    let size = vec2(width, height + 14.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let spoken = format!("{text}. {}", detail.text());
    response.widget_info(|| WidgetInfo::labeled(Role::RadioButton, true, &spoken));
    chosen(&response, Role::RadioButton, on);
    let edge = if response.hovered() {
        now.frame_hover
    } else {
        now.field_stroke
    };
    let center = rect.left_center() + vec2(12.0, 0.0);
    let edge = Stroke::new(1.5, edge);
    ui.painter().circle(center, 10.0, now.card, edge);
    if on {
        ui.painter().circle_filled(center, 5.0, now.gold);
    }
    let at = pos2(rect.left() + 35.0, rect.center().y - height / 2.0);
    let below = at + vec2(0.0, name.size().y);
    ui.painter().galley(at, name, now.text);
    ui.painter().galley(below, detail, now.weak_text);
    focus_ring(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn checkbox(ui: &mut Ui, on: bool, text: &str) -> Response {
    // The text goes on in a second line in a narrow window.
    let width = ui.available_width();
    let galley = lines(
        ui,
        text,
        theme::regular(16.0),
        theme::now().text,
        width - 35.0,
        3,
    );
    let height = (galley.size().y + 12.0).max(44.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, text));
    let square = Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), Vec2::splat(22.0));
    let edge = if response.hovered() {
        theme::now().frame_hover
    } else {
        theme::now().field_stroke
    };
    let (fill, edge) = (theme::now().card, Stroke::new(1.5, edge));
    ui.painter()
        .rect(square, 2.0, fill, edge, StrokeKind::Inside);
    if on {
        tick(ui.painter(), square.center(), theme::now().gold);
    }
    let at = pos2(
        square.right() + 12.0,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, theme::now().text);
    focus_ring(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Around text that the user writes.
pub fn field_frame(edge: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::now().menu)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(2)
        .inner_margin(egui::Margin::symmetric(12, 10))
}

/// A plate with a frame, for text on the wall.
pub fn plate() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::now().plate)
        .stroke(Stroke::new(2.0, theme::now().frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fill_the_space_without_stretching() {
        let part = |picture, space| cover_part(picture, space);
        // Twice as wide as needed: a quarter goes off on both sides.
        let wide = part(vec2(400.0, 100.0), vec2(200.0, 100.0));
        assert_eq!((wide.left(), wide.right()), (0.25, 0.75));
        assert_eq!((wide.top(), wide.bottom()), (0.0, 1.0));
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        assert_eq!(part(vec2(50.0, 25.0), vec2(200.0, 100.0)), whole);
        assert_eq!(part(Vec2::ZERO, vec2(200.0, 100.0)), whole);
    }
}
