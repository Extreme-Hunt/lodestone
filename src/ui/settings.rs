//! The settings, in Jagex's own layout: sections on the left, one page on the
//! right.

use std::path::Path;
use std::time::Duration;

use eframe::egui::accesskit::{Live, Node, Role};
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    self, Align, Color32, CursorIcon, Modal, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, UiKind, WidgetInfo, pos2, vec2,
};

use super::app::{Check, Dialog, Draft, LodestoneApp, Pick, Picture, Task};
use super::order::Order;
use super::play_panel::{STEAM, choice_field};
use super::{theme, widgets};
use crate::clients::{Client, wrapper};
use crate::controller::Command;
use crate::feeds::Game;
use crate::feeds::loader::Want;
use crate::platform;
use crate::preferences::{Background, NEWS_COUNTS};

/// Long enough to see that something happened.
const CHECK_SECONDS: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Characters,
    SimpleView,
    StartAndClose,
    Background,
    OldSchool,
    RuneScape,
    Dragonwilds,
    About,
}

const PAGES: [(Page, &str); 9] = [
    (Page::General, "General"),
    (Page::Characters, "Characters"),
    (Page::SimpleView, "Quick launch"),
    (Page::StartAndClose, "Startup and closing"),
    (Page::Background, "Background"),
    (Page::OldSchool, "Old School"),
    (Page::RuneScape, "RuneScape"),
    (Page::Dragonwilds, "Dragonwilds"),
    (Page::About, "About"),
];

const GOLD_LINE: Color32 = theme::hex(0xF0CF82);
const HEADER: f32 = 60.0;
const SECTIONS: f32 = 200.0;
/// For the dots.
const GRIP: f32 = 44.0;

/// A window in the middle with a title and a way out. Returns whether to
/// close it.
pub(super) fn dialog(
    ctx: &egui::Context,
    title: &str,
    size: egui::Vec2,
    take_keyboard: bool,
    content: impl FnOnce(&mut Ui, Rect),
) -> bool {
    let room = ctx.content_rect().size() - vec2(24.0, 24.0);
    let size = size.min(room);
    let frame = egui::Frame::new()
        .fill(theme::hex(0x1F1F1F))
        .stroke(Stroke::new(1.0, GOLD_LINE))
        .corner_radius(8);
    let shown = Modal::new(egui::Id::unique(title))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(187))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let header = rect.with_max_y(rect.top() + HEADER);
            ui.painter()
                .hline(rect.x_range(), header.bottom(), Stroke::new(1.0, GOLD_LINE));
            let text = header
                .shrink2(vec2(20.0, 0.0))
                .with_max_x(header.right() - 60.0);
            let label = ui.interact(text, ui.scope_id().with("title"), Sense::hover());
            label.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
            let font = theme::carved(23.0);
            widgets::line_in(ui, text, Align::Min, title, font, theme::hex(0xE8BD7C));
            let corner = pos2(header.right() - 30.0, header.center().y);
            let corner = Rect::from_center_size(corner, vec2(44.0, 44.0));
            let name_it = |node: &mut Node| {
                node.set_modal();
                node.set_label(title);
            };
            if let Some(whole) = ui.stack().iter().find(|s| s.kind() == Some(UiKind::Modal)) {
                ctx.accesskit_node_builder(whole.unique_id, name_it);
            }
            content(ui, rect.with_min_y(header.bottom() + 1.0));
            let shut = widgets::area(ui, corner, "close", &format!("Close {title}"));
            let color = if shut.hovered() {
                Color32::WHITE
            } else {
                theme::GOLD
            };
            widgets::cross(ui.painter(), corner.center(), color);
            widgets::focus_ring(ui, &shut);
            if take_keyboard {
                shut.request_focus();
            }
            shut.clicked()
        });
    shown.inner || shown.should_close()
}

/// Scrolls when the content doesn't fit.
pub(super) fn pane(ui: &mut Ui, rect: Rect, name: &str, content: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().id_salt(name).max_rect(rect), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt(name)
            .auto_shrink(false)
            .content_margin(egui::Margin::symmetric(22, 18))
            .show(ui, content);
    });
}

/// A name with an explanation, and room for a button on the right.
pub(super) fn entry(ui: &mut Ui, title: &str, detail: &str, action: impl FnOnce(&mut Ui)) {
    // A line between this and what is above it.
    if ui.min_rect().height() > 0.0 {
        let line = ui.available_rect_before_wrap();
        let stroke = Stroke::new(1.0, theme::HAIRLINE);
        ui.painter().hline(line.x_range(), line.top(), stroke);
        ui.add_space(10.0);
    }
    egui::Sides::new().height(44.0).shrink_left().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(title);
                let detail = RichText::new(detail).size(14.0).color(theme::WEAK_TEXT);
                ui.add(egui::Label::new(detail).wrap());
            });
        },
        action,
    );
    ui.add_space(8.0);
}

impl LodestoneApp {
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context, mut page: Page) {
        let before = page;
        let size = vec2(780.0, 550.0);
        let take_keyboard = std::mem::take(&mut self.focus_dialog);
        let close = dialog(ctx, "Launcher settings", size, take_keyboard, |ui, rect| {
            let (left, right) = rect.split_left_right_at_x(rect.left() + SECTIONS);
            ui.painter()
                .vline(left.right(), rect.y_range(), Stroke::new(1.0, GOLD_LINE));
            ui.scope_builder(UiBuilder::new().id_salt("sections").max_rect(left), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(12.0);
                // All of them fit in the smallest window too.
                let height = (ui.available_height() / PAGES.len() as f32).min(44.0);
                for (this, name) in PAGES {
                    if section(ui, name, height, this == page) {
                        page = this;
                    }
                }
            });
            pane(ui, right, PAGES[page as usize].1, |ui| {
                ui.label(RichText::new(PAGES[page as usize].1).font(theme::semibold(19.0)));
                ui.add_space(8.0);
                match page {
                    Page::General => self.general(ui),
                    Page::Characters => self.characters(ui),
                    Page::SimpleView => self.simple_view_page(ui),
                    Page::StartAndClose => self.start_and_close(ui),
                    Page::Background => self.backgrounds(ui),
                    Page::OldSchool => self.old_school(ui),
                    Page::RuneScape => self.runescape(ui),
                    Page::Dragonwilds => {
                        ui.label(STEAM);
                    }
                    Page::About => self.about(ui),
                }
            });
        });
        if close || page != before {
            self.save_launch_commands();
        }
        if !close {
            self.dialog = Some(Dialog::Settings(page));
            return;
        }
        self.starts_by_itself = None;
        self.forget_update();
        // They get another chance the next time.
        self.previews
            .retain(|_, preview| !matches!(preview, Picture::Failed));
        if self.drafts.values().any(|d| d.error.is_some()) {
            self.error("A launch command isn’t saved: it has a mistake. Open Settings to fix it.");
        }
    }

    fn start_and_close(&mut self, ui: &mut Ui) {
        let by_itself = self.starts_by_itself();
        let text = "Start Lodestone when you sign in to your computer";
        if widgets::checkbox(ui, by_itself, text).clicked() {
            self.set_starts_by_itself(!by_itself);
        }
        if let Some(text) = platform::STARTUP_HINT.filter(|_| by_itself) {
            ui.label(RichText::new(text).size(14.0).color(theme::WEAK_TEXT));
            ui.add_space(6.0);
        }
        let minimise = "Minimise Lodestone when a game starts (not in Quick launch)";
        if widgets::checkbox(ui, self.prefs.minimise_on_launch, minimise).clicked() {
            self.prefs.minimise_on_launch ^= true;
            self.save_preferences();
        }
        if !platform::HAS_TRAY {
            return;
        }
        ui.add_space(14.0);
        let label = "When you close Lodestone";
        ui.label(label);
        ui.add_space(6.0);
        let all = ["Quit", "Keep it in the system tray"];
        let now = self.prefs.close_to_tray.into();
        if let Some(chosen) = choice_field(ui, label, &all, now) {
            self.prefs.close_to_tray = chosen == 1;
            self.save_preferences();
            self.update_tray();
        }
        if self.prefs.close_to_tray {
            ui.add_space(8.0);
            let text = "Click the icon next to the clock to open Lodestone again, or right-click it to quit.";
            ui.label(RichText::new(text).size(14.0).color(theme::WEAK_TEXT));
        }
    }

    /// Which ones the views show, and in which order.
    fn characters(&mut self, ui: &mut Ui) {
        let small = |text: &str| RichText::new(text).size(14.0).color(theme::WEAK_TEXT);
        if self.accounts.is_empty() {
            ui.label("Your characters appear here when you have signed in.");
            return;
        }
        ui.label(small(
            "Untick the characters you don’t want to see. Drag accounts and characters by their dots into the order you want.",
        ));
        let mut accounts = Order::new("accounts");
        for account in self.accounts.clone() {
            ui.add_space(10.0);
            let shown = ui.scope(|ui| {
                let line = account_heading(ui, &account.nickname);
                let mut characters = Order::new(("characters", &account.sub));
                if account.characters.is_empty() {
                    ui.label(small("No characters yet"));
                }
                for at in 0..account.characters.len() {
                    self.character_line(ui, &account, at, &mut characters);
                }
                self.finish_characters(ui, &characters, &account.sub);
                line
            });
            accounts.add(&account.sub, shown.response.rect);
            let line = shown.inner;
            let grip = line.with_min_x(line.right() - GRIP);
            self.grip(ui, &accounts, grip, &account);
        }
        self.finish_order(ui, &accounts);
    }

    fn character_line(
        &mut self,
        ui: &mut Ui,
        account: &crate::settings::AccountEntry,
        at: usize,
        order: &mut Order,
    ) {
        let character = &account.characters[at];
        let (sub, id) = (&account.sub, &character.account_id);
        let is_shown = !self.prefs.is_hidden(sub, id);
        let row = ui.scope(|ui| {
            ui.set_max_width(ui.available_width() - GRIP);
            widgets::checkbox(ui, is_shown, character.name())
        });
        let line = row.inner.rect;
        let line = line.with_max_x(line.right() + GRIP);
        let show = format!("Show {}", character.name());
        let info = || WidgetInfo::selected(Role::CheckBox, true, is_shown, &show);
        row.inner.widget_info(info);
        if row.inner.clicked() {
            self.prefs.toggle_character(sub, id);
            self.save_preferences();
        }
        order.add(id, line);
        self.character_grip(ui, order, line.with_min_x(line.right() - GRIP), account, at);
    }

    fn simple_view_page(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        let small = |text: &str| RichText::new(text).size(14.0).color(theme::WEAK_TEXT);
        ui.label("Buttons for every character");
        ui.label(small(
            "Tick the ones you use, and drag them by their dots into the order you want.",
        ));
        let shown = before.simple_clients();
        let mut order = Order::new("buttons");
        for (at, client) in before.clients_in_order().into_iter().enumerate() {
            let text = match client {
                Client::OldSchool => "Old School official client",
                _ => client.name(),
            };
            let row = ui.scope(|ui| {
                ui.set_max_width(ui.available_width() - GRIP);
                widgets::checkbox(ui, shown.contains(&client), text)
            });
            if row.inner.clicked() {
                self.prefs.toggle_button(client);
            }
            let line = row.inner.rect;
            let line = line.with_max_x(line.right() + GRIP);
            order.add(client.name(), line);
            self.client_grip(ui, &order, line.with_min_x(line.right() - GRIP), at);
        }
        self.finish_clients(ui, &order);
        ui.add_space(4.0);
        example(ui, &self.prefs.simple_clients());
        ui.add_space(8.0);
        if widgets::checkbox(ui, before.show_dragonwilds, "Show Dragonwilds").clicked() {
            self.prefs.show_dragonwilds ^= true;
        }
        ui.add_space(8.0);
        ui.label("Maintenance notices");
        if before.show_notices {
            for game in Game::ALL {
                let is_shown = !before.not_in_simple_view.contains(&game);
                let text = format!("{} notices", game.name());
                if widgets::checkbox(ui, is_shown, &text).clicked() {
                    if is_shown {
                        self.prefs.not_in_simple_view.insert(game);
                    } else {
                        self.prefs.not_in_simple_view.remove(&game);
                    }
                }
            }
        } else {
            ui.label(small("Switched off under General"));
        }
        if self.prefs != before {
            self.save_preferences();
        }
    }

    fn general(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        let notices = "Show maintenance notices";
        if widgets::checkbox(ui, before.show_notices, notices).clicked() {
            self.prefs.show_notices ^= true;
        }
        let updates = "Tell me when there is a new version of Lodestone";
        if !self.updated_by_system
            && widgets::checkbox(ui, before.check_for_updates, updates).clicked()
        {
            self.prefs.check_for_updates ^= true;
            // Whoever switches it on wants to see it.
            self.prefs.closed_update = None;
        }
        ui.add_space(8.0);
        let detail = "Scroll the news to see them all";
        entry(ui, "Recent updates to show", detail, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // From the right.
            for count in NEWS_COUNTS.into_iter().rev() {
                if segment(ui, count, count == self.prefs.news_count) {
                    self.prefs.news_count = count;
                }
            }
        });
        if self.prefs != before {
            self.save_preferences();
        }
    }

    fn backgrounds(&mut self, ui: &mut Ui) {
        let width = (ui.available_width() - 24.0) / 3.0;
        for row in Background::ALL.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for wall in row {
                    self.tile(ui, *wall, width);
                }
            });
            ui.add_space(6.0);
        }
        let text = if self.wall_wanted.is_some() {
            "Loading…"
        } else if self.prefs.background.is_official() {
            "Artwork by Jagex. Lodestone doesn’t include it."
        } else {
            ""
        };
        ui.label(RichText::new(text).color(theme::SOFT_TEXT));
    }

    fn tile(&mut self, ui: &mut Ui, wall: Background, width: f32) {
        let is_chosen = self.prefs.background == wall;
        let own = self.prefs.own_picture.clone();
        let (name, detail) = match wall {
            Background::Castle => ("Castle wall", String::new()),
            Background::Ruin => ("Torchlit ruin", String::new()),
            Background::GreenRuin => ("Green ruin", String::new()),
            Background::TealRuin => ("Teal ruin", String::new()),
            Background::BlueRuin => ("Blue ruin", String::new()),
            Background::PurpleRuin => ("Purple ruin", String::new()),
            Background::PinkRuin => ("Pink ruin", String::new()),
            Background::Official => ("Official wall", "From Jagex’s website".into()),
            Background::OfficialTorches => ("Official torches", "From Jagex’s website".into()),
            Background::Own if is_chosen => ("Your own image", "Click to change".into()),
            Background::Own => (
                "Your own image",
                own.clone().unwrap_or_else(|| "JPG, PNG or WebP".into()),
            ),
        };
        let picture_height = width * 9.0 / 16.0;
        let size = vec2(width, picture_height + 54.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let spoken = format!("{name} {detail}");
        response.widget_info(|| WidgetInfo::labeled(Role::RadioButton, true, spoken.trim_end()));
        widgets::chosen(&response, Role::RadioButton, is_chosen);
        ui.painter().rect_filled(rect, 0.0, theme::PLATE);
        let picture = rect.with_max_y(rect.top() + picture_height).shrink(2.0);
        self.preview(ui, wall, picture, own.is_some());

        let text = Rect::from_min_max(pos2(rect.left(), picture.bottom()), rect.max);
        let text = text.shrink2(vec2(9.0, 5.0));
        let (first, second) = text.split_top_bottom_at_fraction(0.5);
        let title = theme::semibold(16.0);
        widgets::line_in(ui, first, Align::Min, name, title, theme::TEXT);
        let small = theme::regular(14.0);
        widgets::line_in(ui, second, Align::Min, &detail, small, theme::WEAK_TEXT);
        let (thick, color) = match (is_chosen, response.hovered()) {
            (true, _) => (3.0, theme::LINK),
            (false, true) => (2.0, theme::FRAME_HOVER),
            (false, false) => (2.0, theme::INNER_FRAME),
        };
        if is_chosen {
            let at = pos2(text.right() - 6.0, first.center().y);
            widgets::tick(ui.painter(), at, theme::GOLD);
        }
        let stroke = Stroke::new(thick, color);
        ui.painter()
            .rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
        widgets::focus_ring(ui, &response);

        if !response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            return;
        }
        let is_settled = is_chosen && self.wall_wanted.is_none();
        if wall == Background::Own && self.copying_wall {
            self.wall_wanted = Some(wall);
        } else if wall == Background::Own && (own.is_none() || is_settled) {
            if !self.is_picking() {
                self.pick = Some(Pick::Wall);
            }
        } else if !is_chosen || self.wall_wanted.is_some() || self.wall_shown() != Some(wall) {
            self.choose_wall(wall);
        }
    }

    fn preview(&mut self, ui: &Ui, wall: Background, rect: Rect, have_own: bool) {
        ui.painter().rect_filled(rect, 0.0, theme::MENU);
        if wall == Background::Own && !have_own {
            let stroke = Stroke::new(2.5, theme::GOLD);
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
                    theme::SOFT_TEXT,
                );
            }
        }
    }

    fn old_school(&mut self, ui: &mut Ui) {
        ui.label("Game client");
        ui.add_space(6.0);
        self.client_field(ui);
        ui.add_space(14.0);
        if platform::CHOOSES_RUNELITE {
            self.runelite_choice(ui);
        } else {
            let detail = match &self.runelite_version {
                Some(v) => format!("Version {v}. Updates itself when you start it."),
                None => "Not installed yet. The first start downloads it.".into(),
            };
            entry(ui, "RuneLite", &detail, |_| {});
        }
        self.runelite_folder(ui);
        if platform::OLD_SCHOOL.is_some() {
            let version = self.old_school_version.clone();
            let name = "the official Old School client";
            let update = (Task::UpdateOldSchool, Command::UpdateOldSchool);
            self.official_client(ui, "Official client", name, version, update);
        }
        let folder = platform::games_home().join("hdos");
        let about = format!(
            "Made by others, and closed source. Lodestone checks its launcher, not the game that it downloads. Its settings are in {}, for all accounts. For other plugins per character, make a profile in HDOS and set it as that character’s default.",
            short_path(&folder)
        );
        entry(ui, "HDOS", &about, |_| {});
        advanced(ui);
        if !platform::CHOOSES_RUNELITE {
            self.runelite_jar(ui);
        }
        self.launch_command_field(ui, Client::RuneLite, "RuneLite");
        self.launch_command_field(ui, Client::Hdos, "HDOS");
        if platform::OLD_SCHOOL.is_some() {
            self.launch_command_field(ui, Client::OldSchool, "Official client");
        }
    }

    fn runelite_jar(&mut self, ui: &mut Ui) {
        let jar = self.prefs.runelite_jar.clone();
        let detail = match &jar {
            Some(jar) => short_path(jar),
            None => "For a RuneLite that you built yourself".into(),
        };
        let can_choose = !self.is_picking();
        entry(ui, "Your own RuneLite jar", &detail, |ui| {
            let (text, name) = match jar {
                Some(_) => ("Change", "Change your own RuneLite jar"),
                None => ("Choose", "Choose your own RuneLite jar"),
            };
            widgets::only_when(ui, can_choose, |ui| {
                if widgets::quiet_button(ui, text, name).clicked() {
                    self.pick = Some(Pick::RuneLiteJar);
                }
            });
            if jar.is_some()
                && widgets::quiet_button(ui, "Use official", "Use the official RuneLite").clicked()
            {
                self.prefs.runelite_jar = None;
                self.save_preferences();
            }
        });
        let (text, color) = match self.prefs.runelite_jar {
            Some(_) => (
                "Lodestone starts this file without checking it, and it gets your login.",
                theme::WARN,
            ),
            None => (
                "Lodestone can’t check such a file, and it gets your login. Only use one that you trust.",
                theme::WEAK_TEXT,
            ),
        };
        ui.label(RichText::new(text).size(14.0).color(color));
        ui.add_space(12.0);
    }

    fn launch_command_field(&mut self, ui: &mut Ui, client: Client, name: &str) {
        let line = ui.available_rect_before_wrap();
        let stroke = Stroke::new(1.0, theme::HAIRLINE);
        ui.painter().hline(line.x_range(), line.top(), stroke);
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        let label = ui.label(format!("{name} launch command"));
        let small = |text: &str| RichText::new(text).size(14.0);
        let detail = "Starts the game through another program. %command% stands for the game. \
                      That program can use your login, so only add one that you trust.";
        ui.label(small(detail).color(theme::WEAK_TEXT));
        ui.add_space(4.0);

        let mut text = match self.drafts.get(&client) {
            Some(draft) => draft.text.clone(),
            None => self.launch_command(client).to_owned(),
        };
        let has_error = |app: &Self| app.drafts.get(&client).is_some_and(|d| d.error.is_some());
        let stroke = if has_error(self) {
            theme::ERROR
        } else {
            theme::FIELD_STROKE
        };
        let hint = RichText::new(wrapper::GAME).color(theme::WEAK_TEXT);
        let edit = egui::TextEdit::singleline(&mut text)
            .id_salt(("launch command", client))
            .hint_text(hint)
            .char_limit(2000)
            .desired_width(f32::INFINITY)
            .frame(
                egui::Frame::new()
                    .fill(theme::MENU)
                    .stroke(Stroke::new(1.0, stroke))
                    .corner_radius(2)
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            );
        let field = ui.add(edit).labelled_by(label.id);
        widgets::focus_ring(ui, &field);
        if field.changed() {
            // Only takes an error away while typing, never adds one.
            let error = self.drafts.remove(&client).and_then(|d| d.error);
            let error = error.and_then(|_| wrapper::Wrapper::parse_for(client, &text).err());
            self.drafts.insert(client, Draft { text, error });
        }
        if field.lost_focus() {
            self.save_launch_command(client);
        }
        if let Some(error) = self.drafts.get(&client).and_then(|d| d.error.as_ref()) {
            let text = format!("Not saved. {error}.");
            let shown = ui.label(small(&text).color(theme::ERROR));
            widgets::announce(&shown, Live::Polite);
        }
        ui.add_space(8.0);
    }

    fn runelite_folder(&mut self, ui: &mut Ui) {
        let folder = platform::games_home().join(".runelite");
        let about = format!(
            "{}, for all accounts. For other plugins per character, link a RuneLite profile to that character.",
            short_path(&folder)
        );
        entry(ui, "RuneLite’s settings", &about, |ui| {
            widgets::only_when(ui, self.can_act(), |ui| {
                let configure =
                    widgets::quiet_button(ui, "Configure RuneLite", "Configure RuneLite");
                let about = "RuneLite’s own launch options, such as memory, scale and safe mode";
                if configure.on_hover_text(about).clicked() {
                    self.send(Task::Other, Command::ConfigureRuneLite);
                }
            });
        });
    }

    /// macOS: which RuneLite.app is used.
    fn runelite_choice(&mut self, ui: &mut Ui) {
        let detail = match (&self.runelite_app, &self.runelite_found) {
            (Some(_), Some(p)) => {
                format!("Using {}. Clients can share one Dock icon", short_path(p))
            }
            (Some(_), None) => {
                "The RuneLite.app you chose isn’t there. Choose it again or use the official one."
                    .into()
            }
            (None, _) => match &self.runelite_version {
                Some(v) => {
                    format!("Official version {v}, with a Dock icon for each character")
                }
                None => "Not installed yet. The first start downloads it.".into(),
            },
        };
        let can_choose = self.can_act() && !self.is_picking();
        let is_own_choice = self.runelite_app.is_some();
        entry(ui, "RuneLite", &detail, |ui| {
            widgets::only_when(ui, can_choose, |ui| {
                if widgets::quiet_button(ui, "Choose", "Choose RuneLite.app").clicked() {
                    self.pick = Some(Pick::RuneLiteApp);
                }
            });
        });
        if is_own_choice {
            widgets::only_when(ui, can_choose, |ui| {
                if widgets::quiet_button(ui, "Use official", "Use the official RuneLite").clicked()
                {
                    self.send(Task::Other, Command::SetRuneLiteApp { path: None });
                }
            });
        }
    }

    fn runescape(&mut self, ui: &mut Ui) {
        let version = self.rs3_version.clone();
        let update = (Task::UpdateRs3, Command::UpdateRs3);
        self.official_client(ui, "RuneScape client", "RuneScape", version, update);
        advanced(ui);
        self.launch_command_field(ui, Client::RuneScape, "RuneScape");
    }

    /// One that Jagex makes: its version, and a button to get the newest.
    fn official_client(
        &mut self,
        ui: &mut Ui,
        title: &str,
        name: &str,
        version: Option<String>,
        (task, command): (Task, Command),
    ) {
        let updating = self.task == Some(task);
        let detail = match (&version, self.progress) {
            (_, Some(p)) if updating => format!("Downloading {:.0}%", p * 100.0),
            _ if updating => "Checking for updates…".into(),
            (Some(v), _) => format!("Version {v}. Checked at every start."),
            (None, _) => "Not installed yet. The first start downloads it.".into(),
        };
        let action = match version {
            Some(_) => "Check for updates",
            None => "Install",
        };
        let spoken = match version {
            Some(_) => format!("Check for updates of {name}"),
            None => format!("Install {name}"),
        };
        entry(ui, title, &detail, |ui| {
            widgets::only_when(ui, self.can_act(), |ui| {
                if widgets::quiet_button(ui, action, &spoken).clicked() {
                    self.send(task, command);
                }
            });
        });
    }

    fn about(&mut self, ui: &mut Ui) {
        ui.label(concat!("Lodestone ", env!("CARGO_PKG_VERSION")));
        ui.add_space(4.0);
        if self.updated_by_system {
            let text = "New versions come with the updates of your other apps";
            ui.label(RichText::new(text).size(14.0).color(theme::WEAK_TEXT));
        } else {
            self.newest_version(ui);
        }
        ui.add_space(16.0);
        ui.label("An unofficial launcher. Not made or endorsed by Jagex.");
        ui.add_space(8.0);
        let credits = "Castle wall and Torchlit ruin are made from free textures by Poly Haven. \
                       The lettering is Cabin and Cinzel, under the SIL Open Font License.";
        ui.label(RichText::new(credits).size(14.0).color(theme::WEAK_TEXT));
    }

    /// Also after the notice in the window was closed. Its lines keep their
    /// places, so that a check doesn't make them jump.
    fn newest_version(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        // The answer mostly comes at once: too soon to see that it checked.
        let just_clicked = self
            .check_clicked_at
            .is_some_and(|at| now < at + CHECK_SECONDS);
        let updating = self.updating.as_ref().map(|updating| updating.version);
        let newer = updating.or(self.newer()).filter(|_| !just_clicked);
        let is_checking = just_clicked || newer.is_none() && self.check == Check::Running;
        let (text, detail) = if is_checking {
            ("Checking for a new version…".into(), String::new())
        } else if let Some(version) = newer {
            let detail = if self.updating.is_some() {
                "Lodestone closes when it is ready, and opens again"
            } else if self.can_update() {
                "Update installs it and opens Lodestone again"
            } else {
                "Download opens its page in your browser"
            };
            (self.update_text(version), detail.into())
        } else {
            match self.check {
                Check::Done => {
                    ui.ctx().request_repaint_after(Duration::from_secs(60));
                    let ago = now - self.checked_at.unwrap_or(now);
                    ("You have the newest version".into(), checked(ago))
                }
                Check::Failed => (
                    "Couldn’t check for a new version".into(),
                    "Is this computer connected to the internet?".into(),
                ),
                _ => (
                    "Lodestone doesn’t check for new versions by itself".into(),
                    "You can switch that on in General".into(),
                ),
            }
        };
        ui.horizontal(|ui| {
            ui.set_min_height(24.0);
            widgets::announce(&ui.label(text), Live::Polite);
            if is_checking {
                ui.add(egui::Spinner::new().size(16.0).color(theme::GOLD));
            }
        });
        ui.label(RichText::new(detail).size(14.0).color(theme::WEAK_TEXT));
        ui.add_space(8.0);
        if let Some(version) = newer {
            ui.horizontal(|ui| {
                ui.set_min_height(widgets::ROW);
                self.update_buttons(ui, version);
            });
            return;
        }
        let (action, name) = if !is_checking && self.check == Check::Failed {
            ("Try again", "Try again to check for a new version")
        } else {
            ("Check now", "Check for a new version now")
        };
        // Not disabled meanwhile: that would take the keyboard away from it.
        if widgets::quiet_button(ui, action, name).clicked() && !is_checking {
            self.check_clicked_at = Some(now);
            self.check_for_update(ui.ctx());
        }
    }
}

fn checked(seconds_ago: f64) -> String {
    let minutes = (seconds_ago / 60.0) as u64;
    match (minutes / 60, minutes) {
        (0, 0) => "Checked just now".into(),
        (0, 1) => "Checked 1 minute ago".into(),
        (0, _) => format!("Checked {minutes} minutes ago"),
        (1, _) => "Checked 1 hour ago".into(),
        (hours, _) => format!("Checked {hours} hours ago"),
    }
}

/// Above what most people never need.
fn advanced(ui: &mut Ui) {
    ui.add_space(14.0);
    let title = RichText::new("Advanced").font(theme::semibold(16.0));
    ui.label(title.color(theme::GOLD));
    ui.add_space(8.0);
}

fn section(ui: &mut Ui, name: &str, height: f32, is_open: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(SECTIONS - 1.0, height), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    widgets::chosen(&response, Role::Tab, is_open);
    if is_open {
        let glow = Color32::from_rgba_unmultiplied(0x6B, 0x55, 0x30, 0x90);
        ui.painter().rect_filled(rect, 0.0, glow);
        let bar = rect.with_max_x(rect.left() + 4.0);
        ui.painter().rect_filled(bar, 0.0, theme::LINK);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    let text = rect.with_min_x(rect.left() + 20.0);
    let font = theme::regular(16.0);
    widgets::line_in(ui, text, Align::Min, name, font, theme::TEXT);
    if response.has_focus() {
        let stroke = Stroke::new(3.0, Color32::WHITE);
        let ring = rect.shrink(2.0);
        ui.painter()
            .rect_stroke(ring, 3.0, stroke, StrokeKind::Middle);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The name of an account above its characters. Returns its line.
fn account_heading(ui: &mut Ui, name: &str) -> Rect {
    let size = vec2(ui.available_width(), 40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, name));
    let stroke = Stroke::new(1.0, theme::HAIRLINE);
    ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
    let text = rect.with_max_x(rect.right() - GRIP);
    let font = theme::semibold(16.0);
    widgets::line_in(ui, text, Align::Min, name, font, theme::GOLD);
    rect
}

/// How a character looks in Quick launch with these buttons.
fn example(ui: &mut Ui, clients: &[Client]) {
    let size = vec2(ui.available_width(), 54.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let names: Vec<_> = clients.iter().map(|client| client.name()).collect();
    let spoken = format!("Example: {}", names.join(", "));
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    let painter = ui.painter();
    painter.rect(
        rect,
        0.0,
        theme::PLATE,
        Stroke::new(2.0, theme::FRAME),
        StrokeKind::Inside,
    );
    let mut inside = rect.shrink2(vec2(12.0, 10.0));
    for name in names.iter().rev() {
        let button = inside.with_min_x(inside.right() - 94.0);
        painter.rect_filled(button, 3.0, theme::GOLD);
        let font = theme::semibold(15.0);
        widgets::line_in(ui, button, Align::Center, name, font, theme::DARK_TEXT);
        inside.max.x = button.left() - 8.0;
    }
    let font = theme::regular(16.0);
    widgets::line_in(ui, inside, Align::Min, "Character", font, theme::TEXT);
}

/// With ~ for the user's own folder, as macOS and Linux write it.
fn short_path(path: &Path) -> String {
    let home = std::env::home_dir().filter(|_| cfg!(unix));
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn segment(ui: &mut Ui, count: usize, is_chosen: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, widgets::ROW), Sense::click());
    let name = format!("{count} recent updates");
    response.widget_info(|| WidgetInfo::labeled(Role::RadioButton, true, &name));
    widgets::chosen(&response, Role::RadioButton, is_chosen);
    let (fill, color) = match (is_chosen, response.hovered()) {
        (true, _) => (theme::GOLD, theme::DARK_TEXT),
        (false, true) => (theme::FIXED_STROKE, theme::TEXT),
        (false, false) => (theme::MENU, theme::TEXT),
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    let font = theme::semibold(16.0);
    widgets::line_in(ui, rect, Align::Center, &count.to_string(), font, color);
    widgets::focus_ring(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
