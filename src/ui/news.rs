//! The news: one large story and cards below it. Only this part scrolls.

use eframe::egui::accesskit::{Live, Role};
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    self, Align, CornerRadius, Margin, Rect, ScrollArea, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};

use super::app::{Feed, LodestoneApp, Picture};
use super::{surface, theme, widgets};
use crate::feeds::Game;
use crate::feeds::loader::Want;
use crate::feeds::news::Post;
use crate::preferences::Background;

const GAP: Vec2 = vec2(18.0, 14.0);
const EDGE: f32 = 2.0;

impl LodestoneApp {
    pub(super) fn news(&mut self, ui: &mut Ui, wide: bool) {
        let game = self.prefs.game;
        let margin = if wide {
            Margin {
                left: 28,
                right: 18,
                top: 32,
                bottom: 24,
            }
        } else {
            Margin {
                left: 16,
                right: 10,
                top: 28,
                bottom: 20,
            }
        };
        ScrollArea::vertical()
            .id_salt(game)
            .auto_shrink(false)
            .content_margin(margin)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                match self.news.get(&game).map(|news| &news.feed) {
                    Some(Feed::Posts(posts)) => {
                        let posts = posts.clone();
                        self.posts(ui, game, &posts, wide);
                    }
                    Some(Feed::Failed) => self.no_news(ui, game),
                    Some(Feed::Loading) | None => self.waiting(ui, wide),
                }
            });
    }

    fn posts(&mut self, ui: &mut Ui, game: Game, posts: &[Post], wide: bool) {
        let Some((first, others)) = posts.split_first() else {
            return;
        };
        self.story(ui, Some(first), wide);
        ui.add_space(18.0);
        self.heading(ui, game);
        ui.add_space(14.0);
        let count = self.prefs.news_count.min(others.len());
        self.cards(
            ui,
            &others[..count].iter().map(Some).collect::<Vec<_>>(),
            wide,
        );
    }

    /// Empty frames in the same places, so nothing moves when the news comes.
    fn waiting(&mut self, ui: &mut Ui, wide: bool) {
        let place = ui.max_rect().with_max_y(ui.max_rect().top() + 20.0);
        let label = ui.interact(place, ui.scope_id().with("loading"), Sense::hover());
        label.widget_info(|| WidgetInfo::labeled(Role::Label, true, "Loading news"));
        self.story(ui, None, wide);
        ui.add_space(18.0);
        self.heading(ui, self.prefs.game);
        ui.add_space(14.0);
        self.cards(ui, &vec![None; self.prefs.news_count], wide);
    }

    fn heading(&mut self, ui: &mut Ui, game: Game) {
        let edge = Stroke::new(EDGE, theme::now().frame);
        let frame = egui::Frame::new().stroke(edge);
        let place = ui.available_rect_before_wrap();
        let place = place.with_max_y(place.top() + widgets::ROW + 4.0 + EDGE * 2.0);
        surface::bar(ui.painter(), place);
        frame.inner_margin(Margin::symmetric(14, 2)).show(ui, |ui| {
            egui::Sides::new().height(widgets::ROW).show(
                ui,
                |ui| {
                    let text = egui::RichText::new("Recent updates")
                        .font(theme::carved(21.0))
                        .color(theme::now().heading);
                    ui.label(text);
                },
                |ui| {
                    if widgets::link(ui, "View all", "View all news in your browser").clicked() {
                        self.browse(ui.ctx(), game.all_news());
                    }
                },
            );
        });
    }

    fn no_news(&mut self, ui: &mut Ui, game: Game) {
        let frame = widgets::plate().inner_margin(28);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let title = egui::RichText::new("News couldn’t be loaded")
                    .font(theme::semibold(19.0))
                    .color(theme::now().gold);
                let title = ui.label(title);
                widgets::announce(&title, Live::Polite);
                ui.add_space(6.0);
                ui.label("Check your internet connection. You can still play.");
                ui.add_space(16.0);
                if widgets::button(ui, "Try again", "Try loading the news again").clicked() {
                    self.load_news(ui.ctx(), game);
                }
            });
        });
    }

    fn story(&mut self, ui: &mut Ui, post: Option<&Post>, wide: bool) {
        let width = ui.available_width();
        let title_font = theme::carved(25.0);
        let (picture, text_width) = if wide {
            let w = (width - EDGE * 2.0) / 2.1;
            (vec2(w, w * 0.6), width - w - EDGE * 2.0 - 44.0)
        } else {
            let w = width - EDGE * 2.0;
            (vec2(w, w * 0.5), w - 44.0)
        };
        let height = picture.y + EDGE * 2.0 + if wide { 0.0 } else { 132.0 };
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense(post));
        let inner = rect.shrink(EDGE);
        let picture = Rect::from_min_size(inner.min, picture);
        let text_area = if wide {
            inner.with_min_x(picture.right())
        } else {
            inner.with_min_y(picture.bottom())
        };
        plate(ui, rect, post.is_some() && response.hovered());
        self.picture(ui, picture, post);
        let frame = Stroke::new(1.0, theme::now().inner_frame);
        ui.painter()
            .rect_stroke(text_area.shrink(4.0), 0.0, frame, StrokeKind::Inside);
        let Some(post) = post else { return };
        // Three lines of title are kept free, so a short one doesn't move.
        let rows = if wide { 3 } else { 2 };
        let block = if wide { 126.0 } else { 88.0 };
        let mut at = pos2(text_area.left() + 22.0, text_area.center().y - block / 2.0);
        let date_font = theme::regular(14.0);
        let date = widgets::lines(
            ui,
            &post.date,
            date_font,
            theme::now().soft_text,
            text_width,
            1,
        );
        ui.painter().galley(at, date, theme::now().soft_text);
        at.y += 24.0;
        let title = widgets::lines(
            ui,
            &post.title,
            title_font,
            theme::now().title,
            text_width,
            rows,
        );
        let cut = title.elided;
        ui.painter().galley(at, title, theme::now().title);
        self.opens(ui, response, post, cut);
    }

    fn cards(&mut self, ui: &mut Ui, posts: &[Option<&Post>], wide: bool) {
        let columns = if wide { 3 } else { 2 };
        let width = (ui.available_width() - GAP.x * (columns - 1) as f32) / columns as f32;
        let picture_height = (width - EDGE * 2.0) * 9.0 / 16.0;
        let height = EDGE * 2.0 + picture_height + EDGE + 86.0;
        for (n, row) in posts.chunks(columns).enumerate() {
            if n > 0 {
                ui.add_space(GAP.y);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP.x;
                for post in row {
                    self.card(ui, *post, vec2(width, height), picture_height);
                }
            });
        }
    }

    fn card(&mut self, ui: &mut Ui, post: Option<&Post>, size: Vec2, picture_height: f32) {
        let (rect, response) = ui.allocate_exact_size(size, sense(post));
        let hovered = post.is_some() && response.hovered();
        plate(ui, rect, hovered);
        let inner = rect.shrink(EDGE);
        let picture = inner.with_max_y(inner.top() + picture_height);
        self.picture(ui, picture, post);
        let line = Rect::from_min_size(picture.left_bottom(), vec2(inner.width(), EDGE));
        ui.painter().rect_filled(line, 0.0, frame_color(hovered));
        let Some(post) = post else { return };
        let text = Rect::from_min_max(line.left_bottom(), inner.max).shrink2(vec2(12.0, 10.0));
        let date = text.with_max_y(text.top() + 18.0);
        let small = theme::regular(14.0);
        widgets::line_in(
            ui,
            date,
            Align::Min,
            &post.date,
            small,
            theme::now().soft_text,
        );
        let title_font = theme::bold(17.0);
        let title = widgets::lines(
            ui,
            &post.title,
            title_font,
            theme::now().title,
            text.width(),
            2,
        );
        let cut = title.elided;
        let at = date.left_bottom() + vec2(0.0, 5.0);
        ui.painter().galley(at, title, theme::now().title);
        self.opens(ui, response, post, cut);
    }

    /// Makes a story or card a link to its post.
    fn opens(&mut self, ui: &Ui, mut response: egui::Response, post: &Post, cut: bool) {
        let name = format!("{}, {}", post.title, post.date);
        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &name));
        widgets::focus_ring(ui, &response);
        if cut {
            response = response.on_hover_text(&post.title);
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            self.browse(ui.ctx(), post.link.as_str());
        }
    }

    /// That of the newest post, for the example in the settings.
    pub(super) fn newest_picture(&self, painter: &egui::Painter, rect: Rect) {
        painter.rect_filled(rect, 0.0, theme::now().menu);
        let newest = match self.news.get(&self.prefs.game).map(|news| &news.feed) {
            Some(Feed::Posts(posts)) => posts.first(),
            _ => None,
        };
        if let Some(picture) = newest.and_then(|post| self.picture_of(post)) {
            widgets::cover(painter, rect, picture);
        }
    }

    /// Its own, or the castle wall when it has none.
    fn picture_of(&self, post: &Post) -> Option<&egui::TextureHandle> {
        let own = post.picture.as_ref().map(|url| self.pictures.get(url));
        match own {
            Some(Some(Picture::Ready(picture))) => Some(picture),
            Some(None | Some(Picture::Loading)) => None,
            Some(Some(Picture::Failed)) | None => match self.previews.get(&Background::Castle) {
                Some(Picture::Ready(wall)) => Some(wall),
                _ => None,
            },
        }
    }

    /// Asks for the picture the first time it is on screen.
    fn picture(&mut self, ui: &Ui, rect: Rect, post: Option<&Post>) {
        ui.painter().rect_filled(rect, 0.0, theme::now().menu);
        if !ui.is_rect_visible(rect) {
            return;
        }
        let Some(post) = post else { return };
        if let Some(url) = &post.picture {
            self.pictures.entry(url.clone()).or_insert_with(|| {
                self.loader.ask(Want::Picture(url.clone()));
                Picture::Loading
            });
        }
        if let Some(picture) = self.picture_of(post) {
            widgets::cover(ui.painter(), rect, picture);
        }
    }
}

fn frame_color(hovered: bool) -> egui::Color32 {
    if hovered {
        theme::now().frame_hover
    } else {
        theme::now().frame
    }
}

fn plate(ui: &Ui, rect: Rect, hovered: bool) {
    let fill = if hovered {
        theme::now().plate_hover
    } else {
        theme::now().plate
    };
    let stroke = Stroke::new(EDGE, frame_color(hovered));
    ui.painter()
        .rect(rect, CornerRadius::ZERO, fill, stroke, StrokeKind::Inside);
}

/// An empty frame, while the news is loading, is nothing to stop at with the
/// keyboard.
fn sense(post: Option<&Post>) -> Sense {
    match post {
        Some(_) => Sense::click(),
        None => Sense::hover(),
    }
}
