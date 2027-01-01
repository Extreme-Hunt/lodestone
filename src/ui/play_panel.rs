//! The panel on the right: Play, and with whom.

use eframe::egui::accesskit::Role;
use eframe::egui::epaint::RectShape;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, Margin, Popup, PopupCloseBehavior, Rect, RichText,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use super::app::{Dialog, LodestoneApp, Play, Task, utc_clock};
use super::settings::Page;
use super::status::Light;
use super::{surface, theme, widgets};
use crate::auth::api::Character;
use crate::clients::Client;
use crate::controller::Command;
use crate::feeds::{ACCOUNT_SETTINGS, Game};

const FIELD: f32 = 58.0;
/// The space above the title.
const TOP: i8 = 15;
/// The height of the bar with the name of the game.
const TITLE: f32 = 98.0;
const OFFICIAL: &str = "Official client";
pub(super) const STEAM: &str = "Steam handles buying, installing and updating this game.";
pub(super) const ALL_HIDDEN: &str = "All characters are hidden";

impl LodestoneApp {
    pub(super) fn play_panel(&mut self, ui: &mut Ui) {
        let panel = ui.max_rect();
        let (painter, now) = (ui.painter(), theme::now());
        painter.rect_filled(panel, 0.0, now.plate);
        let left = panel.with_max_x(panel.left() + 2.0);
        painter.rect_filled(left, 0.0, now.frame);
        // Painted last, when it is known where there is room for the symbol.
        let cloth = [(); 5].map(|()| painter.add(Shape::Noop));
        let god = self.prefs.god;
        if god.is_none() {
            let title = panel.with_max_y(panel.top() + TITLE);
            surface::bar(painter, title.with_min_x(left.right()));
            let line = Stroke::new(2.0, now.frame);
            painter.hline(panel.x_range(), title.bottom(), line);
        }
        let on_cloth = |ui: &mut Ui, draw: &mut dyn FnMut(&mut Ui)| match god {
            Some(_) => theme::on_cloth(|| draw(ui)),
            None => draw(ui),
        };
        let shown = ScrollArea::vertical()
            .auto_shrink(false)
            .content_margin(Margin {
                left: 16,
                right: 16,
                top: TOP,
                bottom: 20,
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                let top = ui.cursor().top();
                on_cloth(ui, &mut |ui| self.game_title(ui));
                ui.add_space(28.0);
                // Dragonwilds has no servers of Jagex; it keeps the space.
                let size = vec2(ui.available_width(), 22.0);
                let (line, _) = ui.allocate_exact_size(size, Sense::hover());
                if self.prefs.game != Game::Dragonwilds {
                    on_cloth(ui, &mut |ui| {
                        self.status(ui, self.prefs.game, line, Align::Center, false);
                    });
                }
                ui.add_space(14.0);
                egui::Frame::new()
                    .fill(theme::now().card)
                    .stroke(Stroke::new(2.0, theme::now().frame))
                    .corner_radius(2)
                    .inner_margin(15)
                    .show(ui, |ui| self.play_card(ui));
                ui.add_space(12.0);
                on_cloth(ui, &mut |ui| self.links(ui));
                // The cloth doesn't scroll, so neither does the symbol on it.
                let free = panel.top() + f32::from(TOP) + ui.cursor().top() - top;
                let bottom = panel.bottom() - 20.0;
                on_cloth(ui, &mut |ui| self.running_now(ui, bottom));
                free..=bottom
            });
        if let Some(god) = god {
            let side = panel.with_min_x(left.right());
            let free = side
                .with_min_y(*shown.inner.start())
                .with_max_y(*shown.inner.end());
            self.hang_cloth(&ui.painter().clone(), cloth, side, free, god);
        }
    }

    fn game_title(&self, ui: &mut Ui) {
        // Two lines, also for a short name, so Play stays where it is.
        let size = vec2(ui.available_width(), 66.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let title = self.prefs.game.title();
        response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
        let mut job = egui::text::LayoutJob::simple(
            title.into(),
            theme::carved(26.0),
            theme::now().heading,
            rect.width(),
        );
        job.halign = Align::Center;
        job.sections[0].format.line_height = Some(30.0);
        let galley = ui.painter().layout_job(job);
        let at = pos2(rect.center().x, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, theme::now().heading);
    }

    fn play_card(&mut self, ui: &mut Ui) {
        self.play_button(ui);
        // What a game doesn't have keeps its space, so that nothing moves when
        // another tab opens.
        let has_characters = self.prefs.game != Game::Dragonwilds;
        if !has_characters {
            let below = ui.available_rect_before_wrap().translate(vec2(0.0, 16.0));
            // In the space that the characters leave.
            ui.new_child(UiBuilder::new().max_rect(below)).label(STEAM);
        }
        let characters = only_if(has_characters);
        ui.scope_builder(characters, |ui| self.character(ui));
        let has_clients = self.prefs.game == Game::OldSchool;
        let clients = only_if(has_clients);
        ui.scope_builder(clients, |ui| {
            ui.add_space(14.0);
            // As high in both themes.
            let size = vec2(ui.available_width(), 24.0);
            let place = egui::Layout::left_to_right(Align::Center);
            ui.allocate_ui_with_layout(size, place, |ui| ui.label("Game client"));
            ui.add_space(5.0);
            self.client_field(ui);
        });
    }

    fn character(&mut self, ui: &mut Ui) {
        ui.add_space(16.0);
        egui::Sides::new().height(24.0).show(
            ui,
            |ui| ui.label("Character"),
            |ui| {
                let (time, next) = utc_clock();
                let time = RichText::new(time)
                    .font(theme::regular(14.0))
                    .color(theme::now().soft_text);
                ui.label(time).on_hover_text("Game time");
                ui.ctx().request_repaint_after(next);
            },
        );
        ui.add_space(5.0);
        self.character_field(ui);
    }

    /// What the button says, and how far a download is.
    fn play_text(&self, play: &Play, now: f64) -> (String, Option<f32>) {
        if self.task == Some(Task::Launch(self.prefs.game)) {
            return match &self.download {
                Some(d) if d.is_silent(now) => ("Waiting for data…".into(), Some(d.part)),
                Some(d) => (format!("Downloading {:.0}%", d.part * 100.0), Some(d.part)),
                None => ("Starting…".into(), None),
            };
        }
        let text = match play {
            Play::InSteam => "Play on Steam",
            Play::SignIn => "Sign in to Jagex",
            Play::SignInAgain(_) => "Sign in again",
            Play::Start { .. } if self.light(self.prefs.game) == Light::Offline => "Play anyway",
            Play::Start { .. } | Play::NoCharacter => "Play",
        };
        (text.into(), None)
    }

    fn play_button(&mut self, ui: &mut Ui) {
        let play = self.play();
        let works = play == Play::InSteam || (self.can_act() && play != Play::NoCharacter);
        let (text, progress) = self.play_text(&play, ui.input(|i| i.time));
        let ours = self.task == Some(Task::Launch(self.prefs.game));
        let size = vec2(ui.available_width(), 62.0);
        let (rect, response) = ui.allocate_exact_size(size, widgets::clicks(works));
        response.widget_info(|| WidgetInfo::labeled(Role::Button, works, &text));
        let (hot, down) = (response.hovered(), response.is_pointer_button_down_on());
        let is_hot = works && hot && !down;
        let wear = self.wearing.shown;
        paint_play(ui, rect, &text, works || ours, is_hot, progress, wear);
        widgets::focus_ring(ui, &response);
        if !works {
            response.on_hover_text(match play {
                _ if ours => &self.busy_text,
                Play::NoCharacter if self.is_all_hidden() => ALL_HIDDEN,
                Play::NoCharacter => "This account has no characters yet",
                _ => "Lodestone is busy with something else",
            });
        } else if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.do_play(ui.ctx());
        }
    }

    fn character_field(&mut self, ui: &mut Ui) {
        let (name, account, warn) = match self.current() {
            None => (
                "No account yet".to_owned(),
                "Characters appear here".to_owned(),
                false,
            ),
            Some(_) if self.is_all_hidden() => (
                ALL_HIDDEN.to_owned(),
                "Choose them in Settings".to_owned(),
                false,
            ),
            Some((account, character)) => (
                character.map_or("No characters yet".into(), |c| c.name().to_owned()),
                account.nickname.clone(),
                account.needs_sign_in,
            ),
        };
        let is_menu = !self.accounts.is_empty();
        let sense = if is_menu {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD), sense);
        let mut spoken = format!("Character: {name}, {account}");
        if warn {
            spoken += ", sign-in needed";
        }
        response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, is_menu, &spoken));
        surface::field(ui.painter(), rect, is_menu, response.hovered());
        let mut inside = rect.shrink2(vec2(14.0, 8.0));
        if is_menu {
            inside.max.x = rect.right() - surface::ARROW - 8.0;
        }
        let first = inside.with_max_y(inside.top() + 24.0);
        let second = inside.with_min_y(inside.bottom() - 18.0);
        let (big, small) = (theme::regular(18.0), theme::regular(14.0));
        widgets::line_in(ui, first, Align::Min, &name, big, theme::now().text);
        // Next to each other they don't always fit.
        let (text, color) = match warn {
            true => ("Sign-in needed", theme::now().warn),
            false => (account.as_str(), theme::now().weak_text),
        };
        widgets::line_in(ui, second, Align::Min, text, small, color);
        widgets::focus_ring(ui, &response);
        if is_menu {
            let response = response.on_hover_cursor(CursorIcon::PointingHand);
            widgets::opens_menu(&response);
            self.character_menu(&response);
        }
    }

    /// What starts for Old School.
    pub(super) fn client_field(&mut self, ui: &mut Ui) {
        let runelite = match self.own_jar() {
            Some(_) => ("Your own RuneLite", "Own jar"),
            None => ("RuneLite", "RuneLite"),
        };
        let mut all = Vec::from(Client::ALL);
        all.retain(|c| c.game() == Game::OldSchool && c.exists());
        let names = all.iter().map(|client| match client {
            Client::RuneLite => runelite,
            Client::OldSchool => (OFFICIAL, "Official"),
            _ => (client.name(), client.name()),
        });
        let names: Vec<_> = names.collect();
        let now = self.prefs.client(Game::OldSchool);
        let now = all.iter().position(|c| *c == now).unwrap_or(0);
        if let Some(chosen) = choices(ui, "Game client", &names, now) {
            self.prefs.old_school_client = all[chosen];
            self.save_preferences();
        }
    }

    fn is_running(&self, character: &Character) -> bool {
        let mut games = self.running.iter();
        games.any(|game| game.character_id == character.account_id)
    }

    fn character_menu(&mut self, field: &egui::Response) {
        let width = field.rect.width();
        let just_opened =
            !Popup::is_id_open(&field.ctx, Popup::default_response_id(field)) || field.clicked();
        // The rows close it themselves.
        let menu = Popup::menu(field)
            .width(width - 12.0)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        menu.show(|ui| {
            ui.set_width(width - 14.0);
            let window = ui.ctx().content_rect();
            // It opens on the side with the most room.
            let below = window.bottom() - field.rect.bottom();
            let room = below.max(field.rect.top() - window.top()) - 30.0;
            ScrollArea::vertical().max_height(room).show(ui, |ui| {
                let now = self
                    .current()
                    .and_then(|(a, c)| Some((a.sub.clone(), c?.account_id.clone())));
                if self.is_all_hidden() {
                    let choose = widgets::menu_row(ui, "Choose characters", None);
                    widgets::role(&choose, Role::MenuItem);
                    if choose.clicked() {
                        self.open_dialog(Dialog::Settings(Page::Characters), &choose, field.id);
                    }
                }
                for account in self.shown_accounts() {
                    group(ui, &account.nickname, account.needs_sign_in);
                    if account.needs_sign_in {
                        widgets::only_when(ui, self.can_act(), |ui| {
                            let again = widgets::menu_row(ui, "Sign in again", None);
                            widgets::role(&again, Role::MenuItem);
                            let name = format!("Sign in to {} again", account.nickname);
                            if again.accessible_name(name).clicked() {
                                let sub = account.sub.clone();
                                self.send(Task::Other, Command::ReSignIn { sub });
                            }
                        });
                        continue;
                    }
                    if account.characters.is_empty() {
                        let text = RichText::new("No characters yet").color(theme::now().weak_text);
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(text);
                        });
                    }
                    for character in &account.characters {
                        let this = (account.sub.clone(), character.account_id.clone());
                        let is_now = now.as_ref() == Some(&this);
                        let running = self.is_running(character);
                        let row = widgets::menu_choice(ui, character.name(), running, is_now);
                        if is_now && just_opened {
                            row.scroll_to_me(Some(Align::Center));
                        }
                        if row.clicked() {
                            self.choose_character(this.0, this.1);
                        }
                    }
                }
            });
        });
        widgets::back_from_menu(field);
    }

    fn links(&mut self, ui: &mut Ui) {
        let game = self.prefs.game;
        if panel_link(ui, "Community website") {
            self.browse(ui.ctx(), game.website());
        }
        // Dragonwilds is played with a Steam account.
        if game != Game::Dragonwilds && panel_link(ui, "Account and character settings") {
            let account = self.current().map(|(a, _)| a.nickname.clone());
            // The browser may be signed in with another account.
            self.say(match account {
                Some(name) => {
                    format!("Opened in your browser. Make sure you’re signed in there with {name}.")
                }
                None => "Opened in your browser.".into(),
            });
            self.browse(ui.ctx(), ACCOUNT_SETTINGS);
        }
    }

    /// At the bottom when there is room, else after the rest.
    fn running_now(&mut self, ui: &mut Ui, bottom: f32) {
        if self.running.is_empty() {
            return;
        }
        let height = 26.0 + 30.0 * self.running.len() as f32;
        ui.add_space((bottom - height - ui.cursor().top()).max(16.0));
        let top = ui.cursor().top();
        let backdrop = ui.painter().add(Shape::Noop);
        let title = RichText::new("Running now")
            .font(theme::semibold(16.0))
            .color(theme::now().gold);
        ui.label(title);
        ui.add_space(4.0);
        let mut clicked = None;
        for game in &self.running {
            let size = vec2(ui.available_width(), 30.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            if let Some(front) = &game.front {
                let name = show_name(game.client, &game.character);
                let row = widgets::area(ui, rect, ("running", game.id), &name);
                if row.hovered() {
                    ui.painter()
                        .rect_filled(rect, 0.0, theme::now().fixed_stroke);
                }
                widgets::focus_ring(ui, &row);
                if row.clicked() {
                    clicked = Some((game.client, front.clone()));
                }
                row.on_hover_text("Bring it to the front");
            } else {
                let spoken = format!("{}, {}", game.character, game.client);
                let row = ui.interact(
                    rect,
                    ui.scope_id().with(("running", game.id)),
                    Sense::hover(),
                );
                row.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
            }
            let line = Stroke::new(1.0, theme::HAIRLINE);
            ui.painter().hline(rect.x_range(), rect.top(), line);
            let (left, right) = rect.split_left_right_at_fraction(0.65);
            let (big, small) = (theme::regular(16.0), theme::regular(14.0));
            widgets::line_in(
                ui,
                left,
                Align::Min,
                &game.character,
                big,
                theme::now().text,
            );
            widgets::line_in(ui, right, Align::Max, game.client, small, theme::now().good);
        }
        if let Some((client, front)) = clicked {
            self.show_game(client, &front);
        }
        if self.prefs.god.is_some() {
            // The symbol of the banner can be behind it.
            let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.min_rect().bottom());
            let (fill, edge) = (theme::now().card, theme::now().frame);
            let edge = Stroke::new(1.0, edge.gamma_multiply(0.6));
            let rect = rect.expand2(vec2(9.0, 7.0));
            let shape = RectShape::new(rect, 2, fill.gamma_multiply(0.9), edge, StrokeKind::Inside);
            ui.painter().set(backdrop, shape);
        }
    }
}

/// What a screen reader says for bringing a game to the front.
pub(super) fn show_name(client: &str, character: &str) -> String {
    format!("Show {client} as {character}")
}

/// Without `shown` it only takes its space.
fn only_if(shown: bool) -> UiBuilder {
    UiBuilder {
        invisible: !shown,
        ..Default::default()
    }
}

/// Between two choices.
const CHOICE_GAP: f32 = 6.0;

/// All choices next to each other: what each is called, and the text on it.
/// Returns a new choice.
pub(super) fn choices(ui: &mut Ui, label: &str, all: &[(&str, &str)], now: usize) -> Option<usize> {
    /// The least that belongs around the text.
    const AROUND: f32 = 8.0;
    let size = vec2(ui.available_width(), 48.0);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let row = row.shrink2(vec2(0.0, 2.0));
    let font = theme::semibold(15.0);
    let texts = all.iter().map(|(_, text)| {
        let color = theme::now().text;
        widgets::lines(ui, text, font.clone(), color, f32::INFINITY, 1)
    });
    let texts: Vec<_> = texts.collect();
    let count = all.len() as f32;
    let room = row.width() - CHOICE_GAP * (count - 1.0);
    let widest = texts.iter().map(|t| t.size().x).fold(0.0, f32::max);
    let together: f32 = texts.iter().map(|t| t.size().x).sum();
    let works = widgets::is_available(ui);
    let mut left = row.left();
    let mut chosen = None;
    for (n, text) in texts.into_iter().enumerate() {
        // Equal, unless the longest one needs room from the others.
        let width = if widest + AROUND <= room / count {
            room / count
        } else {
            text.size().x + (room - together) / count
        };
        let part = row.with_min_x(left).with_max_x(left + width);
        left += width + CHOICE_GAP;
        let (name, short) = all[n];
        let spoken = format!("{label}: {name}");
        let button = widgets::area_when(ui, works, part, (label, n), &spoken);
        widgets::chosen(&button, Role::RadioButton, n == now);
        let color = if works {
            surface::choice(ui.painter(), part, n == now, button.hovered())
        } else {
            surface::button(ui.painter(), part, surface::Kind::Unavailable, false)
        };
        let at = part.center() - text.size() / 2.0;
        ui.painter()
            .galley_with_override_text_color(at, text, color);
        widgets::focus_ring(ui, &button);
        if button.clicked() && n != now {
            chosen = Some(n);
        }
        if short != name {
            button.on_hover_text(name);
        }
    }
    chosen
}

/// The name of an account above its characters.
fn group(ui: &mut Ui, name: &str, needs_sign_in: bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    let inside = rect.shrink2(vec2(10.0, 0.0));
    let mut left = inside;
    if needs_sign_in {
        let small = theme::regular(14.0);
        let text = widgets::lines(
            ui,
            "Sign-in needed",
            small,
            theme::now().warn,
            f32::INFINITY,
            1,
        );
        left.max.x -= text.size().x + 8.0;
        let at = Align2::RIGHT_CENTER.align_size_within_rect(text.size(), inside);
        ui.painter().galley(at.min, text, theme::now().warn);
    }
    let font = theme::semibold(14.0);
    widgets::line_in(ui, left, Align::Min, name, font, theme::now().gold);
}

fn panel_link(ui: &mut Ui, text: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    let color = if response.hovered() {
        Color32::WHITE
    } else {
        theme::now().link
    };
    let inside = rect.shrink2(vec2(4.0, 0.0));
    let font = theme::regular(15.0);
    widgets::line_in(ui, inside, Align::Min, text, font, color);
    let arrow = pos2(inside.right() - 6.0, rect.center().y);
    widgets::outward(ui.painter(), arrow, color);
    widgets::focus_ring(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub(super) fn paint_play(
    ui: &Ui,
    rect: Rect,
    text: &str,
    lit: bool,
    hot: bool,
    progress: Option<f32>,
    wear: f32,
) {
    let painter = ui.painter();
    let face = rect.shrink(4.0);
    let width = face.width() - 8.0;
    let line = |text: &str, font, color| widgets::lines(ui, text, font, color, width, 1);
    // A download keeps the size that also fits its end.
    let longest = progress.map_or(text, |_| "Downloading 100%");
    let mut fonts = theme::carved_or_smaller((rect.height() * 0.4).clamp(14.0, 22.0));
    // Old School has only two sizes, and the large one is for a large button.
    let largest = (rect.height() * 0.55).max(16.0);
    let font = fonts
        .find(|font| font.size <= largest && !line(longest, font.clone(), theme::DARK_TEXT).elided);
    let font = font.unwrap_or_else(|| theme::semibold(14.0));
    let text_width = line(longest, font.clone(), theme::DARK_TEXT).size().x;
    let color = surface::play(painter, rect, lit, hot, progress, wear, text_width);
    let galley = line(text, font, color);
    let at = face.center() - galley.size() / 2.0;
    painter.galley(at, galley, color);
}
