//! The settings, in Jagex's own layout: sections on the left, one page on the
//! right.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::accesskit::{Live, Node, Role};
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    self, Align, Color32, CursorIcon, Modal, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, UiKind, WidgetInfo, pos2, vec2,
};

use super::app::{Check, Dialog, Draft, LodestoneApp, Pick, Picture, Task};
use super::order::Order;
use super::play_panel::{STEAM, choices};
use super::{surface, theme, widgets};
use crate::clients::{Client, wrapper};
use crate::controller::Command;
use crate::feeds::Game;
use crate::platform;
use crate::preferences::NEWS_COUNTS;

/// Long enough to see that something happened.
const CHECK_SECONDS: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    Makeover,
    General,
    Characters,
    SimpleView,
    StartAndClose,
    Graphics,
    OldSchool,
    RuneScape,
    Dragonwilds,
    About,
}

pub(super) const PAGES: [(Page, &str); 10] = [
    (Page::Makeover, "Makeover Mage"),
    (Page::General, "General"),
    (Page::Characters, "Characters"),
    (Page::SimpleView, "Quick launch"),
    (Page::StartAndClose, "Startup and closing"),
    (Page::Graphics, "Graphics"),
    (Page::OldSchool, "Old School"),
    (Page::RuneScape, "RuneScape"),
    (Page::Dragonwilds, "Dragonwilds"),
    (Page::About, "About"),
];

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
        .fill(theme::now().plate)
        .stroke(Stroke::new(1.0, theme::now().field_stroke))
        .corner_radius(2);
    let shown = Modal::new(egui::Id::unique(title))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(187))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let header = rect.with_max_y(rect.top() + HEADER);
            surface::bar(ui.painter(), header);
            ui.painter().hline(
                rect.x_range(),
                header.bottom(),
                Stroke::new(1.0, theme::now().field_stroke),
            );
            let text = header
                .shrink2(vec2(20.0, 0.0))
                .with_max_x(header.right() - 60.0);
            let label = ui.interact(text, ui.scope_id().with("title"), Sense::hover());
            label.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
            let font = theme::carved(23.0);
            widgets::line_in(ui, text, Align::Min, title, font, theme::now().title);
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
            let button = Rect::from_center_size(corner.center(), vec2(30.0, 30.0));
            surface::close(ui.painter(), button, shut.hovered());
            let color = if shut.hovered() {
                Color32::WHITE
            } else {
                theme::now().gold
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

/// The space beside the content of a page, and above and below it.
const SIDE: i8 = 22;
const ABOVE: i8 = 18;

/// Scrolls when the content doesn't fit. The room for the scroll bar is always
/// free, so that nothing moves when it comes or goes.
pub(super) fn pane(ui: &mut Ui, rect: Rect, name: &str, content: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().id_salt(name).max_rect(rect), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt(name)
            .auto_shrink(false)
            .content_margin(egui::Margin::symmetric(SIDE, ABOVE))
            .show(ui, |ui| {
                let bar = ui.spacing().scroll.allocated_width();
                ui.set_max_width(rect.width() - 2.0 * f32::from(SIDE) - bar);
                content(ui);
            });
    });
}

/// The same for a page that fits, because it scrolls only a part of itself.
fn still_pane(ui: &mut Ui, rect: Rect, content: impl FnOnce(&mut Ui)) {
    let bar = ui.spacing().scroll.allocated_width();
    let mut inside = rect.shrink2(vec2(SIDE.into(), ABOVE.into()));
    inside.max.x -= bar;
    ui.scope_builder(UiBuilder::new().max_rect(inside), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        content(ui);
    });
}

/// A row of choices for one value.
pub(super) fn choose<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    all: &[(T, &str)],
    value: &mut T,
) {
    let names: Vec<_> = all.iter().map(|(_, name)| (*name, *name)).collect();
    let now = all.iter().position(|(one, _)| one == value).unwrap_or(0);
    if let Some(chosen) = choices(ui, label, &names, now) {
        *value = all[chosen].0;
    }
}

/// An explanation.
pub(super) fn small(text: impl Into<String>) -> RichText {
    let font = theme::regular(14.0);
    RichText::new(text).font(font).color(theme::now().weak_text)
}

/// Above a group of settings.
pub(super) fn heading(ui: &mut Ui, text: &str) {
    let shown = RichText::new(text).font(theme::semibold(16.0));
    let response = ui.label(shown.color(theme::now().gold));
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
}

/// A line between what comes next and what is above it, if anything is.
pub(super) fn line_above(ui: &mut Ui) {
    if ui.min_rect().height() > 0.0 {
        let line = ui.available_rect_before_wrap();
        let stroke = Stroke::new(1.0, theme::HAIRLINE);
        ui.painter().hline(line.x_range(), line.top(), stroke);
        ui.add_space(10.0);
    }
}

/// A name with an explanation, and room for a button on the right.
pub(super) fn entry(ui: &mut Ui, title: &str, detail: &str, action: impl FnOnce(&mut Ui)) {
    line_above(ui);
    egui::Sides::new().height(44.0).shrink_left().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(title);
                let detail = small(detail);
                ui.add(egui::Label::new(detail).wrap());
            });
        },
        action,
    );
    ui.add_space(8.0);
}

/// RuneLite's own. Other clients don't say where they keep theirs.
pub(super) fn folders() -> Vec<PathBuf> {
    let home = platform::games_home().join(".runelite");
    vec![home.join("screenshots"), home.join("logs")]
}

impl LodestoneApp {
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context, mut page: Page) {
        let before = page;
        let size = vec2(900.0, 690.0);
        let take_keyboard = std::mem::take(&mut self.focus_dialog);
        let close = dialog(ctx, "Launcher settings", size, take_keyboard, |ui, rect| {
            let (left, right) = rect.split_left_right_at_x(rect.left() + SECTIONS);
            ui.painter().vline(
                left.right(),
                rect.y_range(),
                Stroke::new(1.0, theme::now().field_stroke),
            );
            ui.scope_builder(UiBuilder::new().id_salt("sections").max_rect(left), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(12.0);
                // All of them fit in the smallest window too.
                let is_here = |page| page != Page::Graphics || self.has_graphics;
                let pages = PAGES.into_iter().filter(|(page, _)| is_here(*page));
                let count = pages.clone().count() as f32;
                let height = (ui.available_height() / count).min(44.0);
                for (this, name) in pages {
                    if section(ui, name, height, this == page) {
                        page = this;
                    }
                }
            });
            if page == Page::Makeover {
                still_pane(ui, right, |ui| self.makeover(ui));
                return;
            }
            pane(ui, right, PAGES[page as usize].1, |ui| match page {
                // It has the whole space for itself, see above.
                Page::Makeover => {}
                Page::General => self.general(ui),
                Page::Characters => self.characters(ui),
                Page::SimpleView => self.simple_view_page(ui),
                Page::StartAndClose => self.start_and_close(ui),
                Page::Graphics => self.graphics_page(ui),
                Page::OldSchool => self.old_school(ui),
                Page::RuneScape => self.runescape(ui),
                Page::Dragonwilds => {
                    ui.label(STEAM);
                }
                Page::About => self.about(ui),
            });
        });
        if close || page != before {
            self.save_launch_commands();
        }
        self.settings_page = page;
        // A button on the page may have opened another one.
        if !close && self.dialog.is_none() {
            self.dialog = Some(Dialog::Settings(page));
            return;
        }
        self.starts_by_itself = None;
        self.forget_update();
        self.outside.close();
        self.game_files.close();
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
            ui.label(small(text));
            ui.add_space(6.0);
        }
        let minimise = "Minimise Lodestone when a game starts (not in Quick launch)";
        if widgets::checkbox(ui, self.prefs.minimise_on_launch, minimise).clicked() {
            self.prefs.minimise_on_launch ^= true;
            self.save_preferences();
        }
        if platform::HAS_TRAY {
            self.closing(ui);
        }
        ui.add_space(18.0);
        let title = match self.in_steam {
            Some(_) => "Steam and controllers",
            None => "Controllers",
        };
        heading(ui, title);
        ui.add_space(6.0);
        self.steam_entry(ui);
        let text = "Use Lodestone with a controller";
        if widgets::checkbox(ui, self.prefs.controller, text).clicked() {
            self.prefs.controller ^= true;
            self.save_preferences();
        }
        ui.label(small(
            "The arrows or stick move, A chooses and B goes back. This is for Lodestone; Steam handles the controller in a game.",
        ));
    }

    fn closing(&mut self, ui: &mut Ui) {
        ui.add_space(14.0);
        let label = "When you close Lodestone";
        ui.label(label);
        ui.add_space(6.0);
        let all = ["Quit", "Keep it in the system tray"].map(|text| (text, text));
        let now = self.prefs.close_to_tray.into();
        if let Some(chosen) = choices(ui, label, &all, now) {
            self.prefs.close_to_tray = chosen == 1;
            self.save_preferences();
            self.update_tray();
        }
        if self.prefs.close_to_tray {
            ui.add_space(8.0);
            let text = "Click the icon next to the clock to open Lodestone again, or right-click it to quit.";
            ui.label(small(text));
        }
    }

    /// Which ones the views show, and in which order.
    fn characters(&mut self, ui: &mut Ui) {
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
        let around = ui.available_rect_before_wrap();
        let taken = GRIP + self.shortcut_width(ui);
        let row = ui.scope(|ui| {
            ui.set_max_width(ui.available_width() - taken);
            widgets::checkbox(ui, is_shown, character.name())
        });
        let line = row.inner.rect.with_max_x(around.right());
        let show = format!("Show {}", character.name());
        let info = || WidgetInfo::selected(Role::CheckBox, true, is_shown, &show);
        row.inner.widget_info(info);
        if row.inner.clicked() {
            self.prefs.toggle_character(sub, id);
            self.save_preferences();
        }
        order.add(id, line);
        self.character_grip(ui, order, line.with_min_x(line.right() - GRIP), account, at);
        self.shortcut(ui, line.with_max_x(line.right() - GRIP), character);
    }

    fn simple_view_page(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        ui.label("Buttons for every character");
        ui.label(small(
            "Tick the ones you use, and drag them by their dots into the order you want.",
        ));
        let shown = before.simple_clients();
        let mut order = Order::new("buttons");
        let all = before.clients_in_order();
        for (at, &client) in all.iter().enumerate() {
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
            self.client_grip(ui, &order, line.with_min_x(line.right() - GRIP), &all, at);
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
        self.updates_ahead(ui);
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

    fn old_school(&mut self, ui: &mut Ui) {
        ui.label("Game client");
        ui.add_space(6.0);
        self.client_field(ui);
        ui.add_space(14.0);
        if platform::CHOOSES_RUNELITE {
            self.runelite_choice(ui);
        } else {
            let detail = match &self.runelite_version {
                _ if self.own_jar().is_some() => "Your own jar starts, under Advanced".into(),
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
        self.runelite_folders(ui);
        self.logs_entry(ui);
        advanced(ui, |ui| {
            if !platform::CHOOSES_RUNELITE {
                self.runelite_jar(ui);
            }
            self.launch_command_field(ui, Client::RuneLite, "RuneLite");
            self.launch_command_field(ui, Client::Hdos, "HDOS");
            if platform::OLD_SCHOOL.is_some() {
                self.launch_command_field(ui, Client::OldSchool, "Official client");
            }
        });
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
                theme::now().warn,
            ),
            None => (
                "Lodestone can’t check such a file, and it gets your login. Only use one that you trust.",
                theme::now().weak_text,
            ),
        };
        ui.label(RichText::new(text).font(theme::regular(14.0)).color(color));
        ui.add_space(12.0);
    }

    fn launch_command_field(&mut self, ui: &mut Ui, client: Client, name: &str) {
        line_above(ui);
        ui.spacing_mut().item_spacing.y = 4.0;
        let label = ui.label(format!("{name} launch command"));
        let detail = "Starts the game through another program. %command% stands for the game. \
                      That program can use your login, so only add one that you trust.";
        ui.label(small(detail));
        ui.add_space(4.0);

        let mut text = match self.drafts.get(&client) {
            Some(draft) => draft.text.clone(),
            None => self.launch_command(client).to_owned(),
        };
        let has_error = |app: &Self| app.drafts.get(&client).is_some_and(|d| d.error.is_some());
        let stroke = if has_error(self) {
            theme::now().error
        } else {
            theme::now().field_stroke
        };
        let hint = RichText::new(wrapper::GAME).color(theme::now().weak_text);
        let edit = egui::TextEdit::singleline(&mut text)
            .id_salt(("launch command", client))
            .hint_text(hint)
            .char_limit(2000)
            .desired_width(f32::INFINITY)
            .frame(widgets::field_frame(stroke));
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
            let shown = ui.label(small(&text).color(theme::now().error));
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

    /// Only those that are there.
    fn runelite_folders(&mut self, ui: &mut Ui) {
        let titles = [
            ("Screenshots", "Where RuneLite saves them"),
            (
                "RuneLite’s own logs",
                "Of all characters, for the last month",
            ),
        ];
        for (folder, (title, about)) in folders().into_iter().zip(titles) {
            if !self.folders.contains(&folder) {
                continue;
            }
            entry(ui, title, about, |ui| {
                let name = format!("Open folder: {title}");
                if widgets::quiet_button(ui, "Open folder", &name).clicked() {
                    self.open_folder(ui.ctx(), &folder);
                }
            });
        }
    }

    fn logs_entry(&mut self, ui: &mut Ui) {
        let about = "What your last games said, and why one stopped";
        entry(ui, "Logs", about, |ui| {
            let show = widgets::quiet_button(ui, "Show", "Show logs");
            if show.clicked() {
                self.open_history(None, &show);
            }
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
        self.logs_entry(ui);
        self.game_files_entry(ui);
        advanced(ui, |ui| {
            self.launch_command_field(ui, Client::RuneScape, "RuneScape");
        });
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
        let detail = match (&version, self.progress()) {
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
            ui.label(small(text));
        } else {
            self.newest_version(ui);
        }
        ui.add_space(16.0);
        ui.label("An unofficial launcher. Not made or endorsed by Jagex.");
        ui.add_space(8.0);
        let credits = "Castle wall and Torchlit ruin are made from free textures by Poly Haven. \
                       The lettering is Noto Sans and Cinzel, under the SIL Open Font License, and \
                       the free RuneScape fonts by RuneStar. The symbols on the banners are \
                       Jagex’s artwork, or drawn after it; Lodestone’s licence doesn’t cover them.";
        ui.label(small(credits));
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
                ui.add(egui::Spinner::new().size(16.0).color(theme::now().gold));
            }
        });
        ui.label(small(detail));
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
fn advanced(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.add_space(14.0);
    let size = vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let title = "Advanced";
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
    let (font, color) = (theme::semibold(16.0), theme::now().gold);
    let text = widgets::lines(ui, title, font, color, f32::INFINITY, 1);
    // The line goes on at both sides of it.
    let half = text.size().x / 2.0 + 14.0;
    let middle = rect.center();
    let line = Stroke::new(1.0, theme::now().inner_frame);
    ui.painter()
        .hline(rect.left()..=middle.x - half, middle.y, line);
    ui.painter()
        .hline(middle.x + half..=rect.right(), middle.y, line);
    ui.painter().galley(middle - text.size() / 2.0, text, color);
    ui.add_space(8.0);
    // On its own, so that no other line comes right below this one.
    ui.scope(content);
}

fn section(ui: &mut Ui, name: &str, height: f32, is_open: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(SECTIONS - 1.0, height), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    widgets::chosen(&response, Role::Tab, is_open);
    if is_open {
        surface::open_page(ui.painter(), rect);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    let text = rect.with_min_x(rect.left() + 20.0);
    let font = theme::regular(16.0);
    widgets::line_in(ui, text, Align::Min, name, font, theme::now().text);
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
    widgets::line_in(ui, text, Align::Min, name, font, theme::now().gold);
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
        theme::now().plate,
        Stroke::new(2.0, theme::now().frame),
        StrokeKind::Inside,
    );
    let mut inside = rect.shrink2(vec2(12.0, 10.0));
    // What is left is for "Character".
    let width = ((inside.width() - 80.0) / names.len().max(1) as f32 - 8.0).min(94.0);
    for name in names.iter().rev() {
        let button = inside.with_min_x(inside.right() - width);
        let color = surface::button(painter, button, surface::Kind::Main, false);
        let font = theme::semibold(if width < 90.0 { 13.0 } else { 15.0 });
        widgets::line_in(ui, button, Align::Center, name, font, color);
        inside.max.x = button.left() - 8.0;
    }
    let font = theme::regular(16.0);
    widgets::line_in(ui, inside, Align::Min, "Character", font, theme::now().text);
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
    let color = surface::choice(ui.painter(), rect, is_chosen, response.hovered());
    let font = theme::semibold(16.0);
    widgets::line_in(ui, rect, Align::Center, &count.to_string(), font, color);
    widgets::focus_ring(ui, &response);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
