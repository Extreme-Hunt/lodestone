//! The banner of a god: the wall behind the window, the cloth behind the Play
//! panel, and the choice in the settings.

use eframe::egui::accesskit::Role;
use eframe::egui::epaint::text::LayoutJob;
use eframe::egui::epaint::{Mesh, Vertex, WHITE_UV};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{
    self, Align, Color32, Painter, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureId, Ui,
    Vec2, pos2, vec2,
};

use super::app::{Dialog, LodestoneApp, Picture};
use super::banner::{Roll, Unrolling};
use super::makeover::Part;
use super::play_panel::choices;
use super::settings::Page;
use super::theme::{self, hex, mix};
use super::{banner, settings, top_bar, widgets};
use crate::feeds::loader::{Piece, Want};
use crate::gods::{God, GodStyle, Group};
use crate::preferences::Preferences;

/// The space around the symbol on the cloth.
const AROUND: f32 = 18.0;
/// A smaller symbol is left out.
const SMALLEST: f32 = 96.0;
const LARGEST: f32 = 150.0;

/// A grey picture in a colour that changes from top to bottom: `rows` has the
/// heights, in 0 to 1, each with its colour. `part` is the part of the picture
/// to show. Without the picture it is as light as that is on average.
fn tinted(
    rect: Rect,
    picture: Option<&TextureHandle>,
    part: Rect,
    rows: &[(f32, Color32)],
) -> Shape {
    let mut mesh = Mesh::with_texture(picture.map_or(TextureId::default(), TextureHandle::id));
    for &(y, color) in rows {
        let color = match picture {
            Some(_) => color,
            None => mix(color, Color32::BLACK, 0.55),
        };
        let at = pos2(rect.left(), rect.top() + rect.height() * y);
        let uv = pos2(part.left(), part.top() + part.height() * y);
        for (x, u) in [(0.0, 0.0), (rect.width(), part.width())] {
            mesh.vertices.push(Vertex {
                pos: at + vec2(x, 0.0),
                uv: match picture {
                    Some(_) => uv + vec2(u, 0.0),
                    None => WHITE_UV,
                },
                color,
            });
        }
    }
    banner::strips(&mut mesh);
    Shape::mesh(mesh)
}

/// The whole symbol in the middle of `space`.
fn symbol(space: Rect, picture: &TextureHandle) -> Shape {
    let size = picture.resolution_vec2();
    let size = size * (space.size() / size).min_elem();
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let rect = Rect::from_center_size(space.center(), size);
    let shadow = Color32::from_black_alpha(120);
    let down = vec2(0.0, size.y * 0.025);
    Shape::Vec(vec![
        Shape::image(picture.id(), rect.translate(down), whole, shadow),
        Shape::image(picture.id(), rect, whole, Color32::WHITE),
    ])
}

/// Without the picture only its colour.
pub(super) fn paint_wall(painter: &Painter, rect: Rect, picture: Option<&TextureHandle>, god: God) {
    let part = widgets::cover_part(vec2(1600.0, 770.0), rect.size());
    let color = hex(god.colors().wall);
    let rows = [0.2, 0.53].map(|dark| mix(color, Color32::BLACK, dark));
    painter.add(tinted(
        rect,
        picture,
        part,
        &[(0.0, rows[0]), (1.0, rows[1])],
    ));
}

/// Where the symbol goes in what is free on the cloth, if it fits.
fn place_symbol(free: Rect) -> Option<Rect> {
    let side = (free.height() - 2.0 * AROUND).min(free.width() * 0.5);
    (side >= SMALLEST).then(|| {
        let center = pos2(free.center().x, free.top() + free.height() * 0.46);
        Rect::from_center_size(center, Vec2::splat(side.min(LARGEST)))
    })
}

/// A banner as it hangs in the settings, with a point at the bottom.
fn small_banner(painter: &Painter, rect: Rect, cloth: Option<&TextureHandle>, color: Color32) {
    const SIDES: f32 = 0.86;
    // As wide as the cloth is, and not stretched.
    let part = cloth.map_or(1.0, |cloth| {
        let [width, height] = cloth.resolution().map(|side| side as f32);
        (rect.height() / rect.width() * width / height).min(1.0)
    });
    let color = match cloth {
        Some(_) => color,
        None => mix(color, Color32::BLACK, 0.55),
    };
    let mut mesh = Mesh::with_texture(cloth.map_or(TextureId::default(), TextureHandle::id));
    for (x, y) in [
        (0.0, 0.0),
        (1.0, 0.0),
        (1.0, SIDES),
        (0.5, 1.0),
        (0.0, SIDES),
    ] {
        mesh.vertices.push(Vertex {
            pos: rect.min + rect.size() * vec2(x, y),
            uv: match cloth {
                Some(_) => pos2(x, 0.03 + y * (part - 0.03)),
                None => WHITE_UV,
            },
            color: mix(color, Color32::BLACK, 0.3 * y),
        });
    }
    for n in 1..4 {
        mesh.add_triangle(0, n, n + 1);
    }
    painter.add(mesh);
}

/// Between the banners to choose from.
const GAP: f32 = 10.0;

impl LodestoneApp {
    /// `None` until it is loaded, or when it can't be read.
    pub(super) fn god_piece(&mut self, piece: Piece) -> Option<TextureHandle> {
        let picture = self.god_pictures.entry(piece).or_insert_with(|| {
            self.loader.ask(Want::God(piece));
            Picture::Loading
        });
        match picture {
            Picture::Ready(picture) => Some(picture.clone()),
            Picture::Loading | Picture::Failed => None,
        }
    }

    /// After the page with all banners: lets go of the pictures that nothing
    /// shows any more.
    pub(super) fn drop_god_pieces(&mut self) {
        let is_open = matches!(self.dialog, Some(Dialog::Settings(Page::Makeover)));
        if is_open && self.makeover == Part::God {
            return;
        }
        self.god_found = false;
        let now = self.prefs.god;
        // Among the backgrounds all of them are shown.
        let on_page = is_open && self.makeover == Part::Background;
        let shows_wall = self.wall_shown().is_none();
        self.god_pictures.retain(|piece, _| match piece {
            Piece::Wall(wall) => {
                now.is_some() && (on_page || shows_wall && *wall == self.prefs.god_wall)
            }
            Piece::Cloth => now.is_some(),
            Piece::Symbol(god) | Piece::SmallSymbol(god) => now == Some(*god),
            Piece::SmallCloth => false,
        });
    }

    /// Behind everything, unless a background is chosen.
    pub(super) fn god_wall(&mut self, painter: &Painter, rect: Rect, god: God) {
        let chosen = self.prefs.god_wall;
        let picture = match self.god_piece(Piece::Wall(chosen)) {
            Some(picture) => {
                self.painted_wall = chosen;
                Some(picture)
            }
            // Until it is loaded, the one before it stays.
            None => match self.god_pictures.get(&Piece::Wall(self.painted_wall)) {
                Some(Picture::Ready(before)) => Some(before.clone()),
                _ => None,
            },
        };
        paint_wall(painter, rect, picture.as_ref(), god);
    }

    /// The cloth behind the Play panel, as far as it is down. It goes below
    /// what is in the panel. `free` is where nothing else is.
    pub(super) fn hang_cloth(
        &mut self,
        painter: &Painter,
        [cloth_at, symbol_at, shadow_at, roll_at, shine_at]: [ShapeIdx; 5],
        panel: Rect,
        free: Rect,
        god: God,
    ) {
        let cloth = self.god_piece(Piece::Cloth);
        let picture = self.god_piece(Piece::Symbol(god));
        let color = hex(god.colors().cloth);
        let calm = theme::calm_cloth(color);
        let place = place_symbol(free);
        let mut rows = vec![(0.0, calm)];
        if let Some(place) = place {
            // Its own colour where no text is.
            let y = |y: f32| (y - panel.top()) / panel.height();
            rows.extend([
                (y(free.top()), calm),
                (y(place.center().y), color),
                (y(free.bottom()), calm),
            ]);
        }
        rows.push((1.0, calm));
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let roll = Roll::new(panel, self.unrolling.shown);
        let end = roll.map_or(panel.bottom(), |roll| roll.y);
        let clip = painter.clip_rect();
        let above = painter.with_clip_rect(clip.with_max_y(end.min(clip.bottom())));
        above.set(cloth_at, tinted(panel, cloth.as_ref(), whole, &rows));
        if let (Some(place), Some(picture)) = (place, picture) {
            above.set(symbol_at, symbol(place, &picture));
        }
        if let Some(roll) = roll {
            painter.set(shadow_at, roll.shadow(panel));
            painter.set(roll_at, roll.shape(panel, cloth.as_ref(), calm));
            painter.set(shine_at, roll.shine(panel));
        }
    }

    /// In the stone below the top bar.
    pub(super) fn god_in_stone(&mut self, painter: &Painter, space: Rect, god: God) {
        if let Some(picture) = self.god_piece(Piece::SmallSymbol(god)) {
            painter.add(symbol(space, &picture));
        }
    }

    /// In the example in the settings.
    pub(super) fn small_cloth(
        &mut self,
        painter: &Painter,
        panel: Rect,
        space: Option<Rect>,
        god: God,
    ) {
        let calm = theme::calm_cloth(hex(god.colors().cloth));
        let cloth = self.god_piece(Piece::Cloth);
        // As wide as it hangs next to Play, so only the top of it.
        let part = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 0.42));
        painter.add(tinted(
            panel,
            cloth.as_ref(),
            part,
            &[(0.0, calm), (1.0, calm)],
        ));
        let picture = self.god_piece(Piece::Symbol(god));
        if let (Some(space), Some(picture)) = (space, picture) {
            painter.add(symbol(space, &picture));
        }
    }

    pub(super) fn god_style(&mut self, ui: &mut Ui) {
        let styles = [GodStyle::Subtle, GodStyle::Full];
        let now = styles.iter().position(|s| *s == self.prefs.god_style);
        let names = [("Subtle", "Subtle"), ("Full", "Full")];
        let chosen = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            // As high as the buttons, so that the word is next to their middle.
            ui.set_min_height(48.0);
            ui.label("Colours");
            widgets::only_when(ui, self.prefs.god.is_some(), |ui| {
                choices(ui, "Colours", &names, now.unwrap_or(0))
            })
        });
        if let Some(chosen) = chosen.inner {
            self.prefs.god_style = styles[chosen];
        }
    }

    pub(super) fn god_tiles(&mut self, ui: &mut Ui) {
        /// The longest word of a name fits in this, with the gap next to it.
        const NARROWEST: f32 = 84.0;
        let room = ui.available_width() + GAP;
        let columns = (room / (NARROWEST + GAP)).floor().clamp(1.0, 7.0);
        let width = room / columns - GAP;
        ui.spacing_mut().item_spacing = vec2(GAP, 8.0);
        for group in Group::ALL {
            let none = (group == Group::Gods).then_some(None);
            let gods = God::ALL.iter().filter(|god| god.group() == group);
            let all: Vec<_> = none.into_iter().chain(gods.map(|god| Some(*god))).collect();
            if none.is_none() {
                ui.add_space(10.0);
            }
            settings::heading(ui, group.name());
            for row in all.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    for god in row {
                        self.god_tile(ui, *god, width);
                    }
                });
            }
        }
    }

    /// After a change in the settings.
    pub(super) fn show_skin(&mut self, ctx: &egui::Context, before: &Preferences) {
        if self.prefs.god != before.god {
            self.unrolling = Unrolling::ROLLED_UP;
        }
        if self.prefs.theme == before.theme {
            theme::recolor(ctx, &self.prefs);
        } else {
            theme::apply(ctx, &self.prefs);
        }
        ctx.request_repaint();
    }

    fn god_tile(&mut self, ui: &mut Ui, god: Option<God>, width: f32) {
        let now = theme::now();
        let is_chosen = self.prefs.god == god;
        let name = god.map_or("None", God::name);
        let size = vec2(width, width * 1.45 + 42.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let tile = widgets::area(ui, rect, ("god", name), &format!("Banner: {name}"));
        widgets::chosen(&tile, Role::RadioButton, is_chosen);
        // Only what can be seen is painted, but all of it is there for the
        // keyboard and screen readers.
        if ui.is_rect_visible(rect) {
            let banner = rect.with_max_y(rect.top() + width * 1.45);
            let painter = ui.painter();
            let (cloth, color) = match god {
                Some(god) => {
                    let color = hex(god.colors().cloth);
                    (self.god_piece(Piece::SmallCloth), color)
                }
                None => (None, now.field_stroke),
            };
            small_banner(painter, banner, cloth.as_ref(), color);
            let middle = banner.center() - vec2(0.0, banner.height() * 0.06);
            match god {
                Some(god) => {
                    let space = Rect::from_center_size(middle, Vec2::splat(width * 0.66));
                    if let Some(picture) = self.god_piece(Piece::SmallSymbol(god)) {
                        painter.add(symbol(space, &picture));
                    }
                }
                None => top_bar::cube(painter, middle, width * 0.0055),
            }
            // What it hangs on.
            let (thick, rod) = match (is_chosen, tile.hovered()) {
                (true, _) => (6.0, now.bright_gold),
                (false, true) => (4.0, now.frame_hover),
                (false, false) => (4.0, now.inner_frame),
            };
            painter.rect_filled(banner.with_max_y(banner.top() + thick), 1.0, rod);
            if is_chosen {
                let edge = Stroke::new(2.0, now.bright_gold);
                let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 0.86), (0.5, 1.0), (0.0, 0.86)];
                let corners = corners.map(|(x, y)| banner.min + banner.size() * vec2(x, y));
                painter.add(Shape::closed_line(corners.to_vec(), edge));
            }
            let (font, color) = match is_chosen {
                true => (theme::semibold(14.0), now.bright_gold),
                false => (theme::regular(14.0), now.soft_text),
            };
            // A long word uses some of the space to the next one.
            let room = width + GAP - 2.0;
            let mut text = LayoutJob::simple(name.to_owned(), font, color, room);
            text.halign = Align::Center;
            let text = ui.painter().layout_job(text);
            let at = pos2(rect.center().x, banner.bottom() + 4.0);
            ui.painter().galley(at, text, color);
        }
        widgets::focus_ring(ui, &tile);
        if is_chosen && !self.god_found {
            tile.scroll_to_me(Some(Align::Center));
            self.god_found = true;
        }
        if tile.clicked() {
            self.prefs.god = god;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_symbol_is_whole_or_left_out() {
        let free = |height| Rect::from_min_size(pos2(10.0, 400.0), vec2(310.0, height));
        assert_eq!(place_symbol(free(-20.0)), None);
        assert_eq!(place_symbol(free(SMALLEST + 2.0 * AROUND - 1.0)), None);
        for height in [SMALLEST + 2.0 * AROUND, 200.0, 600.0] {
            let place = place_symbol(free(height)).unwrap();
            assert!(free(height).contains_rect(place), "{height}");
            assert!((SMALLEST..=LARGEST).contains(&place.height()), "{height}");
        }
    }
}
