//! The light that shows whether a game's servers work.

use std::time::SystemTime;

use eframe::egui::accesskit::Role;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Align, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2,
};

use super::app::LodestoneApp;
use super::theme;
use crate::feeds::Game;
use crate::feeds::servers::Servers;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Light {
    Checking,
    Online(Option<u32>),
    /// Online, but Jagex has announced something with a time.
    Announced,
    Offline,
    Unknown,
}

impl Light {
    fn name(self) -> &'static str {
        match self {
            Light::Checking => "Checking…",
            Light::Online(_) => "Online",
            Light::Announced => "Update announced",
            Light::Offline => "Offline",
            Light::Unknown => "Couldn’t check",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Light::Online(_) => theme::now().good,
            Light::Announced => theme::now().warn,
            Light::Offline => theme::now().error,
            Light::Checking | Light::Unknown => theme::now().weak_text,
        }
    }

    fn why(self) -> &'static str {
        match self {
            Light::Checking => "Asking the game servers",
            Light::Online(_) => "The game servers answer",
            Light::Announced => {
                "The game servers answer, but Jagex has announced an update or restart"
            }
            Light::Offline => "The game servers don’t answer, or Jagex has switched the game off",
            Light::Unknown => "No game server could be reached. Is your internet working?",
        }
    }
}

impl LodestoneApp {
    pub(super) fn light(&self, game: Game) -> Light {
        let notice = self.notices.get(&game);
        if notice.is_some_and(|n| n.offline) {
            return Light::Offline;
        }
        match self.servers.get(&game) {
            None => Light::Checking,
            Some(Servers::Offline) => Light::Offline,
            Some(Servers::Unknown) => Light::Unknown,
            Some(Servers::Online(_))
                if notice.is_some_and(|n| {
                    n.is_announcement(SystemTime::now()) && !self.is_restarted(game, n)
                }) =>
            {
                Light::Announced
            }
            Some(Servers::Online(players)) => Light::Online(*players),
        }
    }

    /// One line in `rect`: the light, what it means, and how many are playing.
    /// `with_name` puts the name of the game in front.
    pub(super) fn status(&self, ui: &Ui, game: Game, rect: Rect, align: Align, with_name: bool) {
        const LIGHT: f32 = 16.0;
        const GAP: f32 = 8.0;
        let light = self.light(game);
        let players = match light {
            Light::Online(Some(players)) => Some(format!("{} playing", thousands(players))),
            _ => None,
        };

        let line = |text: &str, font, color| {
            let format = TextFormat::simple(font, color);
            ui.painter()
                .layout_job(LayoutJob::single_section(text.to_owned(), format))
        };
        let name = with_name.then(|| line(game.name(), theme::semibold(16.0), theme::now().gold));
        let state = line(light.name(), theme::semibold(16.0), light.color());
        let count = players
            .as_deref()
            .map(|text| line(text, theme::regular(16.0), theme::now().soft_text));

        let before = name.as_ref().map_or(0.0, |n| n.size().x + 12.0);
        let after = count.as_ref().map_or(0.0, |c| GAP + c.size().x);
        let width = before + LIGHT + GAP + state.size().x + after;
        let left = match align {
            Align::Min => rect.left(),
            Align::Center => rect.center().x - width / 2.0,
            Align::Max => rect.right() - width,
        };
        let line = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
        let id = ui.scope_id().with(("status", game));
        let response = ui.interact(line, id, Sense::hover());
        let spoken = [
            Some(format!("{} servers: {}", game.name(), light.name())),
            players,
        ];
        let spoken: Vec<String> = spoken.into_iter().flatten().collect();
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, spoken.join(", ")));
        response.on_hover_text(light.why());

        let middle = rect.center().y;
        let mut x = left;
        let put = |galley: std::sync::Arc<eframe::egui::Galley>, x: f32| {
            let at = pos2(x, middle - galley.size().y / 2.0);
            ui.painter().galley(at, galley, theme::now().text);
        };
        if let Some(name) = name {
            put(name, x);
            x += before;
        }
        paint(ui, pos2(x + LIGHT / 2.0, middle), light);
        x += LIGHT + GAP;
        let end = x + state.size().x + GAP;
        put(state, x);
        if let Some(count) = count {
            put(count, end);
        }
    }
}

/// Each has its own shape too, for who can't tell the colours apart.
pub(super) fn paint(ui: &Ui, center: Pos2, light: Light) {
    let painter = ui.painter();
    let color = light.color();
    let mark = Stroke::new(2.0, theme::now().plate);
    let at = |x: f32, y: f32| center + vec2(x, y);
    match light {
        Light::Online(_) => {
            painter.circle_filled(center, 8.0, color);
            let tick = vec![at(-3.8, 0.2), at(-1.2, 2.8), at(3.8, -2.6)];
            painter.add(Shape::line(tick, mark));
        }
        Light::Announced => {
            let corners = vec![at(0.0, -7.5), at(8.0, 7.0), at(-8.0, 7.0)];
            painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
            painter.line_segment([at(0.0, -2.5), at(0.0, 2.0)], mark);
            painter.line_segment([at(0.0, 3.6), at(0.0, 5.4)], mark);
        }
        Light::Offline => {
            let square = Rect::from_center_size(center, vec2(15.0, 15.0));
            painter.rect_filled(square, CornerRadius::same(3), color);
            painter.line_segment([at(-3.2, -3.2), at(3.2, 3.2)], mark);
            painter.line_segment([at(-3.2, 3.2), at(3.2, -3.2)], mark);
        }
        Light::Checking | Light::Unknown => {
            painter.circle_stroke(center, 7.0, Stroke::new(2.0, color));
            if light == Light::Unknown {
                painter.line_segment([at(-3.0, 0.0), at(3.0, 0.0)], Stroke::new(2.0, color));
            }
        }
    }
}

/// 108472 becomes "108,472".
fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_numbers_get_commas() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (108_472, "108,472"),
            (1_000_000, "1,000,000"),
        ] {
            assert_eq!(thousands(n), text);
        }
    }
}
