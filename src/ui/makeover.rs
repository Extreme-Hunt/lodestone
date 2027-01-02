//! The page in the settings for how Lodestone looks: a small Lodestone to
//! click on, and below it the choices for the part that was clicked.

use eframe::egui::accesskit::Role;
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    Align, Color32, CursorIcon, FontId, Rect, Response, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use super::app::{LodestoneApp, Pick, Picture};
use super::play_panel::paint_play;
use super::settings::{choose, small};
use super::{stray, surface, theme, widgets};
use crate::feeds::loader::{Piece, Want};
use crate::gods::{God, GodWall};
use crate::play_button::{Look, Renewal, Speed};
use crate::preferences::{Background, Theme};

/// What can be changed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Part {
    #[default]
    Theme,
    God,
    Background,
    Play,
}

const PARTS: [(Part, &str); 4] = [
    (Part::Theme, "Theme"),
    (Part::God, "Banner"),
    (Part::Background, "Background"),
    (Part::Play, "Play button"),
];

/// A choice for what is behind everything.
#[derive(Clone, Copy)]
enum Wall {
    /// The wall of the god whose banner hangs.
    OfGod(God, GodWall),
    Own(Background),
}

/// How large the window is that the example shows.
const EXAMPLE: Vec2 = vec2(1240.0, 428.0);
/// The part of it down to below Play, which is always there.
const LEAST: f32 = 272.0;
/// Smaller than this it says nothing any more.
const SMALLEST: f32 = 0.33;
/// What the rows of buttons below the example need, with the style and the
/// space around them.
const BUTTONS: f32 = 146.0;
/// A whole banner with its name, and the line around it for the keyboard.
const CHOICE: f32 = 201.0;

/// How large the example is, and how much of its height is there. The choices
/// go first: without room for both there is no example, because the buttons
/// do the same.
fn example_size(page: Vec2) -> Option<Vec2> {
    let room = page.y - BUTTONS - CHOICE;
    let scale = (page.x / EXAMPLE.x).min(room / LEAST);
    (scale >= SMALLEST).then(|| vec2(EXAMPLE.x * scale, room.min(EXAMPLE.y * scale)))
}

impl LodestoneApp {
    pub(super) fn makeover(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        let example = example_size(ui.max_rect().size());
        if let Some(size) = example {
            self.example(ui, size);
            ui.add_space(12.0);
        }
        choose(ui, "Change", &PARTS, &mut self.makeover);
        ui.add_space(10.0);
        if self.makeover == Part::God {
            self.god_style(ui);
            ui.add_space(10.0);
        }
        // Its scroll bar goes where that of other pages is, so that nothing
        // moves when it comes or goes.
        let mut room = ui.available_rect_before_wrap();
        let (width, height) = (room.width(), room.height());
        room.max.x += ui.spacing().scroll.allocated_width();
        ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
            ScrollArea::vertical()
                .id_salt(self.makeover as usize)
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_max_width(width);
                    match self.makeover {
                        Part::Theme => self.themes(ui),
                        Part::God => self.god_tiles(ui),
                        Part::Background => self.backgrounds(ui),
                        Part::Play => self.play_look(ui, example.is_none()),
                    }
                });
        });
        if self.prefs != before {
            self.show_skin(ui.ctx(), &before);
            self.save_preferences();
        }
    }

    /// Lodestone in small, as it looks now. Every part of it opens its
    /// choices. Only for the mouse: the buttons below it do the same.
    fn example(&mut self, ui: &mut Ui, size: Vec2) {
        let row = vec2(ui.available_width(), size.y);
        let (row, _) = ui.allocate_exact_size(row, Sense::hover());
        let whole = Rect::from_center_size(row.center(), size);
        let mut inside = ui.new_child(UiBuilder::new().max_rect(whole));
        inside.set_clip_rect(whole.intersect(ui.clip_rect()));
        self.paint_example(&mut inside, whole);
    }

    fn paint_example(&mut self, ui: &mut Ui, whole: Rect) {
        let scale = whole.width() / EXAMPLE.x;
        let place = |x: f32, y: f32, width: f32, height: f32| {
            let place = Rect::from_min_size(pos2(x, y), vec2(width, height)) * scale;
            place.translate(whole.min.to_vec2())
        };
        let now = theme::now();
        let painter = ui.painter().clone();
        let bar = place(0.0, 0.0, 1240.0, 78.0);
        let side = place(930.0, 78.0, 310.0, 350.0);
        let wall = place(0.0, 78.0, 930.0, 350.0);
        let play = place(964.0, 207.0, 242.0, 62.0);

        self.background(&painter, whole.with_min_y(bar.bottom()));
        let frame = Stroke::new(1.0, now.frame);
        for (rect, is_title) in [
            (place(28.0, 112.0, 874.0, 250.0), false),
            (place(28.0, 382.0, 874.0, 80.0), true),
        ] {
            painter.rect(rect, 0.0, now.card, frame, StrokeKind::Inside);
            let text = match is_title {
                true => rect
                    .with_max_y(rect.top() + 46.0 * scale)
                    .shrink2(vec2(8.0, 0.0)),
                false => rect.with_min_x(rect.center().x + 12.0 * scale),
            };
            let (words, color) = match is_title {
                true => ("Recent updates", now.gold),
                false => ("News", now.title),
            };
            let font = carved_at(26.0 * scale);
            widgets::line_in(ui, text, Align::Min, words, font, color);
            if !is_title {
                let picture = rect.with_max_x(rect.center().x - 12.0 * scale).shrink(1.0);
                self.newest_picture(&painter, picture);
            }
        }

        painter.rect_filled(side, 0.0, now.plate);
        if let Some(god) = self.prefs.god {
            // Whole or left out, as on Home.
            let symbol = place(1039.0, 300.0, 92.0, 108.0);
            let symbol = (symbol.bottom() <= whole.bottom()).then_some(symbol);
            self.small_cloth(&painter, side, symbol, god);
        }
        painter.vline(side.left(), side.y_range(), Stroke::new(1.5, now.frame));
        let title = place(930.0, 92.0, 310.0, 60.0);
        let draw = || {
            let (font, color) = (carved_at(28.0 * scale), theme::now().heading);
            widgets::line_in(ui, title, Align::Center, "RuneScape", font, color);
        };
        match self.prefs.god {
            Some(_) => theme::on_cloth(draw),
            None => draw(),
        }
        let card = play.expand(15.0 * scale);
        painter.rect(card, 0.0, now.card, frame, StrokeKind::Inside);
        paint_play(ui, play, "Play", true, false, None, self.wearing.shown);

        surface::bar(&painter, bar);
        let edge = bar.with_min_y(bar.bottom() - 2.0);
        painter.rect_filled(edge, 0.0, now.frame);
        let brand = place(48.0, 0.0, 420.0, 76.0);
        super::top_bar::cube(&painter, brand.left_center(), 0.34 * scale);
        let text = brand.with_min_x(brand.left() + 30.0 * scale);
        let font = theme::bold((19.0 * scale).max(10.0));
        widgets::line_in(ui, text, Align::Min, "Lodestone", font, now.gold);
        self.stone(&painter, edge.center(), 24.0 * scale, scale);
        painter.rect_stroke(whole, 0.0, frame, StrokeKind::Inside);

        // What is on top comes last.
        for (rect, part) in [
            (wall, Part::Background),
            (bar, Part::Theme),
            (side, Part::God),
            (play, Part::Play),
        ] {
            let id = ui.make_persistent_id(("example", part as usize));
            let rect = rect.intersect(whole);
            let area = ui.interact(rect, id, Sense::CLICK);
            let name = PARTS[part as usize].1;
            if area.hovered() {
                let white = Color32::from_white_alpha(22);
                let line = Stroke::new(2.0, Color32::WHITE);
                ui.painter()
                    .rect(rect, 0.0, white, line, StrokeKind::Inside);
            }
            let area = area.on_hover_cursor(CursorIcon::PointingHand);
            if area.on_hover_text(name).clicked() {
                self.makeover = part;
            }
        }
    }

    fn themes(&mut self, ui: &mut Ui) {
        let themes = [
            (Theme::RuneScape, "RuneScape"),
            (Theme::OldSchool, "Old School"),
        ];
        choose(ui, "Theme", &themes, &mut self.prefs.theme);
        ui.add_space(4.0);
        ui.label(small("The letters, frames and buttons of that game"));
    }

    /// How worn Play looks.
    fn play_look(&mut self, ui: &mut Ui, needs_example: bool) {
        if self.prefs.theme == Theme::OldSchool {
            ui.label(small("Only wears in the RuneScape theme"));
            return;
        }
        if needs_example {
            // As large as the real one.
            let (play, _) = ui.allocate_exact_size(vec2(244.0, 62.0), Sense::hover());
            paint_play(ui, play, "Play", true, false, None, self.wearing.shown);
            ui.add_space(10.0);
        }
        ui.label("How worn it is");
        ui.add_space(6.0);
        let button = &mut self.prefs.play_button;
        let looks = [
            (Look::New, "New"),
            (Look::LightlyUsed, "Lightly used"),
            (Look::Worn, "Worn"),
            (Look::Old, "Old"),
            (Look::WearsWithUse, "Wears with use"),
        ];
        choose(ui, "Play button", &looks, &mut button.look);
        if button.look != Look::WearsWithUse {
            return;
        }
        ui.add_space(10.0);
        ui.label("How fast it wears");
        ui.add_space(6.0);
        let speeds = [
            (Speed::Slowly, "Slowly"),
            (Speed::Normally, "Normally"),
            (Speed::Quickly, "Quickly"),
        ];
        choose(ui, "How fast it wears", &speeds, &mut button.speed);
        let clicks = button.speed.clicks();
        ui.label(small(format!("Old after starting {clicks} games")));
        ui.add_space(10.0);
        ui.label("New again");
        ui.add_space(6.0);
        let renewals = [
            (Renewal::EveryWeek, "Every week"),
            (Renewal::EveryMonth, "Every month"),
            (Renewal::Never, "Never"),
        ];
        let mut renewal = button.renewal;
        choose(ui, "New again", &renewals, &mut renewal);
        if renewal != button.renewal {
            button.choose_renewal(renewal, (self.today)());
        }
        ui.label(small(match button.renewal {
            Renewal::EveryWeek => "On Monday",
            Renewal::EveryMonth => "On the first day of the month",
            Renewal::Never => "Once old, it stays old",
        }));
    }

    fn backgrounds(&mut self, ui: &mut Ui) {
        const GAP: f32 = 12.0;
        /// The names fit in this.
        const NARROWEST: f32 = 130.0;
        // Without a choice the wall of the god is there.
        let first = match self.prefs.god {
            Some(god) => GodWall::ALL.map(|wall| Wall::OfGod(god, wall)).to_vec(),
            None => vec![Wall::Own(Background::Plain)],
        };
        let others = Background::ALL
            .into_iter()
            .filter(|b| *b != Background::Plain);
        let all: Vec<_> = first.into_iter().chain(others.map(Wall::Own)).collect();
        let room = ui.available_width() + GAP;
        let columns = (room / (NARROWEST + GAP)).floor().clamp(1.0, 4.0);
        let width = room / columns - GAP;
        for row in all.chunks(columns as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for wall in row {
                    self.tile(ui, *wall, width);
                }
            });
            ui.add_space(6.0);
        }
        if self.prefs.background.is_official() {
            let text = "Artwork by Jagex. Lodestone doesn’t include it.";
            ui.label(RichText::new(text).color(theme::now().soft_text));
        }
    }

    fn god_wall_tile(&mut self, ui: &mut Ui, god: God, wall: GodWall, width: f32) {
        let is_chosen = self.prefs.background == Background::Plain && self.prefs.god_wall == wall;
        let detail = match (god, wall) {
            // One sentence over its three walls.
            (God::KreathTakla, GodWall::Smooth) => vec!["It spreads...".into()],
            (God::KreathTakla, GodWall::Stone) => vec!["From beyond...".into()],
            (God::KreathTakla, GodWall::Rough) => vec!["It consumes... all...".into()],
            _ => {
                let name = god.name();
                // Of "Dragonkin (Nodon)", that says which one it is.
                let inside = name.rsplit_once('(').map(|(_, inside)| inside);
                let short = inside.map(|name| format!("Of {}", name.trim_end_matches(')')));
                let all = [format!("Of {name}"), name.to_owned()];
                all.into_iter().chain(short).collect()
            }
        };
        let (tile, picture) = tile_frame(ui, wall.name(), &detail, is_chosen, width);
        let painted = self.god_piece(Piece::Wall(wall));
        super::gods::paint_wall(ui.painter(), picture, painted.as_ref(), god);
        if tile.clicked() {
            self.prefs.god_wall = wall;
            self.choose_wall(Background::Plain);
        }
    }

    fn tile(&mut self, ui: &mut Ui, wall: Wall, width: f32) {
        let wall = match wall {
            Wall::Own(wall) => wall,
            Wall::OfGod(god, wall) => return self.god_wall_tile(ui, god, wall, width),
        };
        let is_chosen = self.prefs.background == wall;
        let own = self.prefs.own_picture.clone();
        let (name, detail) = match wall {
            Background::Plain => ("Plain", String::new()),
            Background::Castle => ("Castle wall", String::new()),
            Background::Ruin => ("Torchlit ruin", String::new()),
            Background::GreenRuin => ("Green ruin", String::new()),
            Background::TealRuin => ("Teal ruin", String::new()),
            Background::BlueRuin => ("Blue ruin", String::new()),
            Background::PurpleRuin => ("Purple ruin", String::new()),
            Background::PinkRuin => ("Pink ruin", String::new()),
            Background::Official => ("Official wall", "From Jagex’s site".into()),
            Background::OfficialTorches => ("Official torches", "From Jagex’s site".into()),
            Background::Own if is_chosen => ("Your own image", "Click to change".into()),
            Background::Own => (
                "Your own image",
                own.clone().unwrap_or_else(|| "JPG, PNG or WebP".into()),
            ),
        };
        let detail = match self.wall_wanted == Some(wall) {
            true => "Loading…".into(),
            false => detail,
        };
        let (response, picture) = tile_frame(ui, name, &[detail], is_chosen, width);
        self.preview(ui, wall, picture, own.is_some());
        if !response.clicked() {
            return;
        }
        let is_settled = is_chosen && self.wall_wanted.is_none();
        let is_there = self.wall_shown() == Some(wall);
        if wall == Background::Own && self.copying_wall {
            self.wall_wanted = Some(wall);
        } else if wall == Background::Own && (own.is_none() || is_settled) {
            if !self.is_picking() {
                self.pick = Some(Pick::Wall);
            }
        } else if is_settled && is_there {
            self.choose_wall(Background::Plain);
        } else {
            // Another click on it takes it away again.
            stray::after_click(ui.ctx());
            self.choose_wall(wall);
        }
    }

    fn preview(&mut self, ui: &Ui, wall: Background, rect: Rect, have_own: bool) {
        if wall == Background::Plain {
            surface::plain(ui.painter(), rect);
            return;
        }
        ui.painter().rect_filled(rect, 0.0, theme::now().menu);
        if wall == Background::Own && !have_own {
            let stroke = Stroke::new(2.5, theme::now().gold);
            let (center, arm) = (rect.center(), 11.0);
            ui.painter()
                .hline(center.x - arm..=center.x + arm, center.y, stroke);
            ui.painter()
                .vline(center.x, center.y - arm..=center.y + arm, stroke);
            return;
        }
        let preview = self.previews.entry(wall).or_insert_with(|| {
            self.loader.ask(Want::Preview(wall));
            Picture::Loading
        });
        match preview {
            Picture::Ready(picture) => widgets::cover(ui.painter(), rect, picture),
            Picture::Loading => {}
            Picture::Failed => {
                let font = theme::regular(14.0);
                widgets::line_in(
                    ui,
                    rect,
                    Align::Center,
                    "No preview",
                    font,
                    theme::now().soft_text,
                );
            }
        }
    }
}

/// A picture with a name and a detail below it: the first of `details` that
/// fits. Returns where the picture goes.
fn tile_frame(
    ui: &mut Ui,
    name: &str,
    details: &[String],
    is_chosen: bool,
    width: f32,
) -> (Response, Rect) {
    let picture_height = width * 9.0 / 16.0;
    let size = vec2(width, picture_height + 54.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let spoken = format!("{name} {}", details[0]);
    response.widget_info(|| WidgetInfo::labeled(Role::RadioButton, true, spoken.trim_end()));
    widgets::chosen(&response, Role::RadioButton, is_chosen);
    ui.painter().rect_filled(rect, 0.0, theme::now().plate);
    let picture = rect.with_max_y(rect.top() + picture_height).shrink(2.0);

    let text = Rect::from_min_max(pos2(rect.left(), picture.bottom()), rect.max);
    let text = text.shrink2(vec2(9.0, 5.0));
    let (first, second) = text.split_top_bottom_at_fraction(0.5);
    let title = theme::semibold(16.0);
    widgets::line_in(ui, first, Align::Min, name, title, theme::now().text);
    let small = theme::regular(14.0);
    let color = theme::now().weak_text;
    let fits = |detail: &&String| {
        !widgets::lines(ui, detail, small.clone(), color, second.width(), 1).elided
    };
    let detail = details.iter().find(fits).or(details.last());
    let detail = detail.map_or("", String::as_str);
    widgets::name_in(ui, second, detail, small.size, color);
    let (thick, color) = match (is_chosen, response.hovered()) {
        (true, _) => (3.0, theme::now().link),
        (false, true) => (2.0, theme::now().frame_hover),
        (false, false) => (2.0, theme::now().inner_frame),
    };
    if is_chosen {
        let at = pos2(text.right() - 6.0, first.center().y);
        widgets::tick(ui.painter(), at, theme::now().gold);
    }
    let stroke = Stroke::new(thick, color);
    ui.painter()
        .rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
    widgets::focus_ring(ui, &response);
    (response.on_hover_cursor(CursorIcon::PointingHand), picture)
}

/// Carved letters as large as they can be in the small Lodestone.
fn carved_at(size: f32) -> FontId {
    let mut fonts = theme::carved_or_smaller(size.max(14.0));
    fonts
        .find(|font| font.size <= size.max(16.0))
        .unwrap_or_else(|| theme::semibold(14.0))
}
