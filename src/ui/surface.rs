//! What the two themes paint in a different shape: bars, tabs, buttons and
//! fields.

use std::f32::consts::PI;

use eframe::egui::epaint::{Mesh, StrokeKind};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{self, Color32, Painter, Rect, Shape, Stroke, Vec2, vec2};

use super::theme::{self, Face, hex};
use super::{wear, widgets};
use crate::preferences::Theme;

fn is_old_school() -> bool {
    theme::current() == Theme::OldSchool
}

/// Behind the tabs and behind titles.
pub fn bar(painter: &Painter, rect: Rect) {
    let [top, bottom] = theme::now().bar;
    widgets::gradient(painter, rect, top, bottom);
    if is_old_school() {
        return;
    }
    let light = rect.with_max_y(rect.top() + 1.0);
    painter.rect_filled(light, 0.0, Color32::from_white_alpha(20));
}

/// The background without a wall: dark, a little lighter at the top.
pub fn plain(painter: &Painter, rect: Rect) {
    const STEPS: u32 = 32;
    let now = theme::now();
    let (center, out) = (rect.center_top(), rect.size().length());
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, now.plain_light);
    for n in 0..=STEPS {
        let side = Vec2::angled(n as f32 * PI / STEPS as f32);
        mesh.colored_vertex(center + side * out, now.plain);
    }
    for n in 1..=STEPS {
        mesh.add_triangle(0, n, n + 1);
    }
    painter.with_clip_rect(rect).add(mesh);
}

/// Behind the name of a game in the top bar.
pub fn tab(painter: &Painter, rect: Rect, is_open: bool, is_hot: bool) {
    let now = theme::now();
    if is_hot && !is_open {
        painter.rect_filled(rect, 0.0, theme::HOVER);
    }
    if is_old_school() {
        if is_open {
            painter.rect_filled(rect, 0.0, now.open_tab);
            let line = rect.with_min_y(rect.bottom() - 4.0);
            painter.rect_filled(line, 0.0, now.gold);
        }
        return;
    }
    if is_open {
        painter.rect_filled(rect, 0.0, now.open_tab);
        let line = rect.with_max_y(rect.top() + 3.0);
        painter.rect_filled(line, 0.0, now.gold);
    }
    let side = Stroke::new(1.0, now.inner_frame);
    painter.vline(rect.left(), rect.y_range(), side);
    painter.vline(rect.right(), rect.y_range(), side);
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What most people click, or what is chosen.
    Main,
    Other,
    Unavailable,
}

/// Returns the colour of its text.
pub fn button(painter: &Painter, rect: Rect, kind: Kind, is_hot: bool) -> Color32 {
    let now = theme::now();
    let Face {
        top,
        bottom,
        edge,
        text,
    } = match (kind, is_hot) {
        (Kind::Main, true) => now.main_hot,
        (Kind::Main, false) => now.main,
        (Kind::Other, true) => now.other_hot,
        (Kind::Other, false) => now.other,
        (Kind::Unavailable, _) => now.unavailable,
    };
    if is_old_school() {
        let edge = Stroke::new(1.0, edge);
        painter.rect(rect, 3.0, top, edge, StrokeKind::Inside);
        return text;
    }
    painter.rect_filled(rect, 3.0, hex(0x0B0906));
    let face = rect.shrink(1.0);
    painter.rect_filled(face, 2.0, edge);
    let face = face.shrink(1.0);
    widgets::gradient(painter, face, top, bottom);
    let light = face.with_max_y(face.top() + 1.0);
    painter.rect_filled(light, 0.0, Color32::from_white_alpha(38));
    text
}

/// One of a row of choices.
pub fn choice(painter: &Painter, rect: Rect, is_chosen: bool, is_hot: bool) -> Color32 {
    let kind = if is_chosen { Kind::Main } else { Kind::Other };
    let text = button(painter, rect, kind, is_hot);
    match (is_chosen, is_hot) {
        (true, _) => theme::now().bright_gold,
        (false, true) => text,
        (false, false) => theme::now().soft_text,
    }
}

/// The large button to start a game, with its `wear` from 0 to 1. Returns the
/// colour of its text, which is `text_width` wide.
pub fn play(
    painter: &Painter,
    rect: Rect,
    is_lit: bool,
    is_hot: bool,
    progress: Option<f32>,
    wear: f32,
    text_width: f32,
) -> Color32 {
    let now = theme::now();
    let face = if is_hot { now.play.hot } else { now.play.face };
    let left_over = |face: Rect| {
        progress.map(|done| face.with_min_x(face.left() + face.width() * done.clamp(0.0, 1.0)))
    };
    if is_old_school() {
        let edge = if is_lit { face.edge } else { now.fixed_stroke };
        let edge = Stroke::new(2.0, edge);
        painter.rect(rect, 3.0, face.top, edge, StrokeKind::Inside);
        if let Some(left) = left_over(rect.shrink(2.0)) {
            painter.rect_filled(left, 0.0, now.play.left);
        }
        return if is_lit { face.text } else { now.soft_text };
    }
    let (top, bottom, edge) = if is_lit {
        (face.top, face.bottom, face.edge)
    } else {
        (hex(0x9A8F78), hex(0x877C66), hex(0xB5AA92))
    };
    let dull = |color| wear::dull(color, wear);
    painter.rect_filled(rect, 2.0, now.play.outline);
    let face = rect.shrink(1.0);
    painter.rect_filled(face, 1.0, dull(edge));
    let face = face.shrink(wear::RIM);
    wear::on_rim(painter, face, wear);
    widgets::gradient(painter, face, dull(top), dull(bottom));
    if let Some(left) = left_over(face) {
        painter.rect_filled(left, 0.0, dull(now.play.left));
    }
    let strength = wear::strength(text_width, face.width());
    wear::on_face(painter, face, wear, strength);
    theme::DARK_TEXT
}

/// How wide the arrow of a menu is.
pub const ARROW: f32 = 36.0;

/// Something that opens a menu, or, without one, only shows what is chosen.
pub fn field(painter: &Painter, rect: Rect, is_menu: bool, is_hot: bool) {
    let now = theme::now();
    let edge = match (is_menu, is_hot) {
        (false, _) => now.fixed_stroke,
        (true, false) => now.field_stroke,
        (true, true) => now.gold,
    };
    let stroke = Stroke::new(1.0, edge);
    if is_old_school() {
        painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
    } else {
        painter.rect(rect, 2.0, hex(0x0C0A08), stroke, StrokeKind::Inside);
    }
    if !is_menu {
        return;
    }
    let arrow = rect.with_min_x(rect.right() - ARROW);
    if !is_old_school() {
        let inside = arrow.shrink(1.0);
        widgets::gradient(painter, inside, now.arrow[0], now.arrow[1]);
        painter.vline(arrow.left(), inside.y_range(), stroke);
    }
    widgets::chevron(painter, arrow.center(), now.gold);
}

/// Behind the cross that closes a dialog.
pub fn close(painter: &Painter, rect: Rect, is_hot: bool) {
    if is_old_school() {
        return;
    }
    let (top, bottom) = match is_hot {
        true => (0xA83A34, 0x6E1F1C),
        false => (0x7E2A26, 0x4A1614),
    };
    painter.rect_filled(rect, 2.0, theme::now().frame);
    widgets::gradient(painter, rect.shrink(2.0), hex(top), hex(bottom));
}

/// The open page in the list of the settings.
pub fn open_page(painter: &Painter, rect: Rect) {
    if is_old_school() {
        painter.rect_filled(rect, 0.0, theme::now().open_tab);
        let line = rect.with_max_x(rect.left() + 4.0);
        painter.rect_filled(line, 0.0, theme::now().link);
    } else {
        button(painter, rect.shrink2(vec2(6.0, 1.0)), Kind::Main, false);
    }
}

/// Gives all text in the window a small shadow. Call when everything else is
/// painted.
pub fn shadows(ctx: &egui::Context) {
    let layers: Vec<_> = ctx.memory(|memory| memory.layer_ids().collect());
    ctx.graphics_mut(|graphics| {
        for layer in layers {
            let list = graphics.entry(layer);
            let count = list.all_entries().len();
            for n in 0..count {
                list.mutate_shape(ShapeIdx(n), |clipped| {
                    if let Shape::Text(text) = &clipped.shape {
                        let first = text.galley.job.sections.first();
                        let color = text
                            .override_text_color
                            .or(first.map(|section| section.format.color))
                            .filter(|&color| color != Color32::PLACEHOLDER)
                            .unwrap_or(text.fallback_color);
                        // An emoji keeps its colours, so its shadow would be a second one.
                        let mut glyphs = text.galley.rows.iter().flat_map(|row| &row.glyphs);
                        if color == theme::DARK_TEXT || glyphs.any(|glyph| glyph.is_color) {
                            return;
                        }
                        let mut shadow = text.clone();
                        shadow.pos += vec2(1.0, 1.0);
                        shadow.override_text_color = Some(Color32::from_black_alpha(color.a()));
                        let both = vec![shadow.into(), clipped.shape.clone()];
                        clipped.shape = Shape::Vec(both);
                    }
                });
            }
        }
    });
}
