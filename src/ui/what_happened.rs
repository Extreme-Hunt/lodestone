//! What happened to the last games that were started, and what they said.

use std::path::Path;
use std::time::UNIX_EPOCH;

use eframe::egui::accesskit::{Live, Role};
use eframe::egui::epaint::StrokeKind;
use eframe::egui::{
    self, Align, EventFilter, FontId, Key, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, Vec2, WidgetInfo, style::ScrollAnimation, vec2,
};

use super::app::{Crash, Dialog, LodestoneApp, Task};
use super::play_panel::choices;
use super::settings::{dialog, small};
use super::{surface, theme, widgets};
use crate::clients::Client;
use crate::clients::game_log::{self, Cause, End, Ending};
use crate::clients::rs3::World;
use crate::controller::Command;
use crate::feeds::loader::{Got, Want};
use crate::preferences::Start;

const SIZE: egui::Vec2 = vec2(900.0, 690.0);
const STARTS: f32 = 236.0;
const START: f32 = 58.0;
/// Longer lines are cut off in the window, but not in a copy.
const LINE: usize = 400;
const COPIED_SECONDS: f64 = 2.0;
/// Until then a game stopped right after its start.
const AT_ONCE: u64 = 10;

/// The last starts, as far as the window knows them.
#[derive(Default)]
pub(super) struct History {
    starts: Option<Vec<game_log::Start>>,
    /// Something changed since they were asked for.
    pub is_old: bool,
    /// By the name of its file.
    chosen: Option<String>,
    log: Option<Log>,
    only_problems: bool,
    /// Shows the next game that starts.
    pub follow: bool,
    copied_at: Option<f64>,
}

struct Log {
    file: String,
    text: String,
    lines: Vec<(Kind, String)>,
    /// It may have more in it by now.
    is_old: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Warning,
    Error,
}

impl History {
    pub fn take_starts(&mut self, got: Option<Got>) {
        let starts = match got {
            Some(Got::Starts(starts)) => starts,
            _ => vec![],
        };
        if self.chosen.is_none() {
            self.chosen = starts.first().map(|start| start.file.clone());
        }
        self.starts = Some(starts);
        // It stays until the new one is there, or it would lose the keyboard.
        if let Some(log) = &mut self.log {
            log.is_old = true;
        }
    }

    pub fn take_log(&mut self, file: &str, got: Option<Got>) {
        let text = match got {
            Some(Got::GameLog(text)) => text,
            _ => String::new(),
        };
        self.log = Some(Log {
            file: file.to_owned(),
            lines: lines(&text),
            text,
            is_old: false,
        });
    }

    pub fn choose(&mut self, file: &str) {
        self.chosen = Some(file.to_owned());
        self.copied_at = None;
    }
}

/// The lines, and which of them tell of a problem. What belongs to one, such
/// as where in the program it was, comes in the lines after it.
fn lines(text: &str) -> Vec<(Kind, String)> {
    let mut last = Kind::Plain;
    let kinds = text.lines().map(|line| {
        let is_more = line.starts_with([' ', '\t']) || line.starts_with("Caused by:");
        if !is_more {
            let has = |words: &[&str]| words.iter().any(|word| line.contains(word));
            last = if has(&["ERROR", "FATAL", "Exception", "Error:"]) || line.starts_with('#') {
                Kind::Error
            } else if has(&["WARN"]) {
                Kind::Warning
            } else {
                Kind::Plain
            };
        }
        let shown = line.replace('\t', "    ");
        (last, shown.chars().take(LINE).collect())
    });
    kinds.collect()
}

impl LodestoneApp {
    /// Opens it at the log with this name, or at the newest.
    pub(super) fn open_history(&mut self, log: Option<&str>, clicked: &egui::Response) {
        if let Some(log) = log {
            self.history.choose(log);
        } else {
            self.history.chosen = None;
        }
        // From the settings, the keyboard goes back to what opened those.
        let back = self.opened_from.take().unwrap_or(clicked.id);
        self.open_dialog(Dialog::WhatHappened, clicked, back);
    }

    pub(super) fn what_happened(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.history.is_old) {
            self.loader.ask(Want::Starts);
        }
        let take_keyboard = std::mem::take(&mut self.focus_dialog);
        let close = dialog(ctx, "What happened", SIZE, take_keyboard, |ui, rect| {
            let Some(starts) = self.history.starts.clone() else {
                return;
            };
            if starts.is_empty() {
                let inside = rect.shrink(22.0);
                ui.new_child(UiBuilder::new().max_rect(inside))
                    .label("Nothing yet. What a game says appears here once you have started one.");
                return;
            }
            let (left, right) = rect.split_left_right_at_x(rect.left() + STARTS);
            let line = Stroke::new(1.0, theme::now().field_stroke);
            ui.painter().vline(left.right(), rect.y_range(), line);
            ui.scope_builder(UiBuilder::new().id_salt("starts").max_rect(left), |ui| {
                ScrollArea::vertical()
                    .auto_shrink(false)
                    .content_margin(Margin::symmetric(0, 12))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for start in &starts {
                            self.start_row(ui, start);
                        }
                    });
            });
            let chosen = self.history.chosen.as_ref();
            let chosen = starts.iter().find(|start| Some(&start.file) == chosen);
            let inside = right.shrink2(vec2(22.0, 18.0));
            let place = UiBuilder::new().id_salt("start").max_rect(inside);
            ui.scope_builder(place, |ui| match chosen {
                Some(start) => self.one_start(ui, start),
                // Such as of an account that was removed.
                None => _ = ui.label("The log of that game is no longer there."),
            });
        });
        // One of the buttons may have opened something else.
        if !close && self.dialog.is_none() {
            self.dialog = Some(Dialog::WhatHappened);
        }
    }

    fn is_running_still(&self, start: &game_log::Start) -> bool {
        let mut games = self.running.iter();
        games.any(|game| game.log.as_ref() == Some(&start.file))
    }

    /// Its log is made before the last download.
    fn is_starting(&self, start: &game_log::Start) -> bool {
        let newest = self.history.starts.iter().flatten().next();
        start.end.is_none()
            && matches!(self.task, Some(Task::Launch(_)))
            && newest.is_some_and(|newest| newest.file == start.file)
    }

    fn start_row(&mut self, ui: &mut Ui, start: &game_log::Start) {
        let who = format!("{}, {}", start.character, start.client.name());
        let how = match start.end.map(|end| end.ending) {
            _ if self.is_running_still(start) => "Running".to_owned(),
            _ if self.is_starting(start) => "Starting".to_owned(),
            Some(Ending::ByItself) => format!("Stopped by itself, {}", ago(start)),
            Some(Ending::Stopped) => format!("Stopped by you, {}", ago(start)),
            Some(Ending::Normal) => format!("Closed, {}", ago(start)),
            None => format!("Started {}", ago(start)),
        };
        let is_chosen = self.history.chosen.as_ref() == Some(&start.file);
        let size = vec2(ui.available_width(), START);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let spoken = format!("{who}. {how}");
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
        widgets::chosen(&response, Role::Tab, is_chosen);
        if is_chosen {
            surface::open_page(ui.painter(), rect);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, theme::HOVER);
        }
        let inside = rect.shrink2(vec2(20.0, 8.0));
        let (first, second) = inside.split_top_bottom_at_fraction(0.52);
        let (big, little) = (theme::semibold(16.0), theme::regular(14.0));
        let (text, soft) = (theme::now().text, theme::now().soft_text);
        widgets::line_in(ui, first, Align::Min, &who, big, text);
        widgets::line_in(ui, second, Align::Min, &how, little, soft);
        widgets::focus_ring(ui, &response);
        if response.clicked() {
            self.history.choose(&start.file);
        }
    }

    fn one_start(&mut self, ui: &mut Ui, start: &game_log::Start) {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        let (title, why) = if self.is_running_still(start) {
            let title = format!("{} is running", start.client.name());
            (title, "This is what it said until now.".to_owned())
        } else if self.is_starting(start) {
            let title = format!("{} is starting", start.client.name());
            (title, "It may still be downloading.".to_owned())
        } else {
            told(start.client, start.end)
        };
        let size = vec2(ui.available_width(), 30.0);
        let (rect, heading) = ui.allocate_exact_size(size, Sense::hover());
        heading.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &title));
        // Cut in stone it may be too wide.
        let fonts = theme::carved_or_smaller(21.0);
        let color = theme::now().title;
        let fits = |font| {
            let text = widgets::lines(ui, &title, font, color, f32::INFINITY, 1);
            (text.size().x <= rect.width()).then_some(text)
        };
        if let Some(text) = fonts.into_iter().find_map(fits) {
            let at = rect.left_center() - vec2(0.0, text.size().y / 2.0);
            ui.painter().galley(at, text, color);
        } else {
            let font = theme::semibold(18.0);
            widgets::line_in(ui, rect, Align::Min, &title, font, color);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(why).color(theme::now().soft_text));
        ui.add_space(12.0);
        self.helping_buttons(ui, start);
        ui.horizontal(|ui| {
            let room = vec2(ui.available_width() - 260.0, 48.0);
            let (place, _) = ui.allocate_exact_size(room, Sense::hover());
            let font = theme::semibold(16.0);
            widgets::line_in(ui, place, Align::Min, "Log", font, theme::now().text);
            ui.allocate_ui(vec2(252.0, 48.0), |ui| {
                let all = ["Everything", "Only problems"].map(|name| (name, name));
                let now = self.history.only_problems.into();
                if let Some(chosen) = choices(ui, "Lines of the log", &all, now) {
                    self.history.only_problems = chosen == 1;
                }
            });
        });
        ui.add_space(10.0);
        let all = ui.available_rect_before_wrap();
        let foot = widgets::ROW + 14.0;
        let log = all.with_max_y(all.bottom() - foot);
        self.log_lines(ui, log, &start.file);
        let foot = all.with_min_y(log.bottom() + 14.0);
        ui.scope_builder(UiBuilder::new().max_rect(foot), |ui| {
            self.log_buttons(ui, start);
        });
    }

    fn helping_buttons(&mut self, ui: &mut Ui, start: &game_log::Start) {
        let Some(end) = start.end else { return };
        let is_full = end.cause == Some(Cause::OutOfMemory) && start.client == Client::RuneLite;
        let again = (end.ending == Ending::ByItself)
            .then(|| self.again(start.client.name(), &start.character_id))
            .flatten();
        if !is_full && again.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            if is_full {
                widgets::only_when(ui, self.can_act(), |ui| {
                    let text = "Give RuneLite more memory";
                    if widgets::button(ui, text, text).clicked() {
                        self.send(Task::Other, Command::ConfigureRuneLite);
                    }
                });
            }
            if let Some(again) = again
                && self.again_button(ui, again)
            {
                self.history.follow = true;
            }
        });
        ui.add_space(12.0);
    }

    /// To start the same again, while its character is still there.
    fn again(&self, client: &str, character_id: &str) -> Option<Start> {
        let client = Client::ALL.into_iter().find(|c| c.name() == client)?;
        let mut accounts = self.accounts.iter();
        let account = accounts.find(|account| {
            let mut characters = account.characters.iter();
            characters.any(|c| c.account_id == character_id)
        })?;
        Some(Start {
            client,
            sub: account.sub.clone(),
            character_id: character_id.to_owned(),
            world: World::Live,
        })
    }

    /// Returns whether it was clicked.
    fn again_button(&mut self, ui: &mut Ui, again: Start) -> bool {
        let works = self.can_start() && !self.is_queued(&again);
        let clicked = widgets::only_when(ui, works, |ui| {
            widgets::quiet_button(ui, "Play again", "Play again").clicked()
        });
        if clicked {
            self.start(again);
        }
        clicked
    }

    fn log_lines(&mut self, ui: &mut Ui, rect: Rect, file: &str) {
        let (fill, edge) = (ui.visuals().extreme_bg_color, theme::now().field_stroke);
        let edge = Stroke::new(1.0, edge);
        ui.painter().rect(rect, 0.0, fill, edge, StrokeKind::Inside);
        let log = self.history.log.as_ref().filter(|log| log.file == file);
        if log.is_none_or(|log| log.is_old) {
            self.loader.ask(Want::GameLog(file.to_owned()));
        }
        let Some(log) = log else { return };
        let only_problems = self.history.only_problems;
        let wanted = |(kind, _): &&(Kind, String)| !only_problems || *kind != Kind::Plain;
        let shown: Vec<_> = log.lines.iter().filter(wanted).collect();
        let keys = scroll_keys(ui, rect, &mut self.pad.scrolls);
        let inside = rect.shrink2(vec2(12.0, 8.0));
        let place = UiBuilder::new().id_salt((file, only_problems));
        ui.scope_builder(place.max_rect(inside), |ui| {
            ui.set_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect()));
            if shown.is_empty() {
                let text = match log.lines.is_empty() {
                    false => "No problems in this log.",
                    true => "The game said nothing.",
                };
                ui.label(RichText::new(text).color(theme::now().soft_text));
                return;
            }
            let font = FontId::monospace(13.0);
            let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
            ui.spacing_mut().item_spacing.y = 3.0;
            // What happened last is at the end.
            ScrollArea::both()
                .auto_shrink(false)
                .stick_to_bottom(true)
                .show_rows(ui, height, shown.len(), |ui, rows| {
                    if keys != Vec2::ZERO {
                        ui.scroll_with_delta_animation(keys, ScrollAnimation::none());
                    }
                    for (kind, line) in &shown[rows] {
                        let color = match kind {
                            Kind::Plain => theme::now().soft_text,
                            Kind::Warning => theme::now().warn,
                            Kind::Error => theme::now().error,
                        };
                        let text = RichText::new(line).font(font.clone()).color(color);
                        ui.add(egui::Label::new(text).extend());
                    }
                });
        });
    }

    fn log_buttons(&mut self, ui: &mut Ui, start: &game_log::Start) {
        let now = ui.input(|i| i.time);
        let is_copied = self
            .history
            .copied_at
            .is_some_and(|at| now - at < COPIED_SECONDS);
        let is_running = self.is_running_still(start);
        egui::Sides::new().height(widgets::ROW).shrink_left().show(
            ui,
            |ui| {
                let text = if is_running {
                    "Copy log leaves out your login. The file in the folder can have it until the game ends."
                } else {
                    "Your login isn’t in it, but names can be. It stays on this computer."
                };
                ui.add(egui::Label::new(small(text)).wrap());
            },
            |ui| {
                if widgets::quiet_button(ui, "Open folder", "Open the folder with logs").clicked() {
                    let folder = self.logs.clone();
                    self.open_folder(ui.ctx(), &folder);
                }
                let text = if is_copied { "Copied" } else { "Copy log" };
                let copy = widgets::quiet_button(ui, text, text);
                widgets::announce(&copy, Live::Polite);
                if copy.clicked()
                    && let Some(log) = &self.history.log
                    && log.file == start.file
                {
                    ui.copy_text(for_others(start, &log.text));
                    self.history.copied_at = Some(now);
                    ui.request_repaint_after_secs(COPIED_SECONDS as f32);
                }
            },
        );
    }

    pub(super) fn open_folder(&mut self, ctx: &egui::Context, folder: &Path) {
        let failure = "Couldn’t open the folder";
        self.open(ctx, &folder.to_string_lossy(), failure);
    }

    /// The message about games that stopped by themselves. Returns whether to
    /// close it.
    pub(super) fn crash_message(&mut self, ui: &mut Ui) -> bool {
        let (title, detail) = self.crash_text();
        let crash = self.crashes.last();
        let log = crash.and_then(|crash| crash.game.log.clone());
        let again = match &self.crashes[..] {
            [crash] => self.again(crash.game.client, &crash.game.character_id),
            _ => None,
        };
        let mut close = false;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            let spoken = format!("{title}. {detail}");
            let text = ui.vertical(|ui| {
                let title = RichText::new(title).font(theme::semibold(16.0));
                ui.add(egui::Label::new(title.color(theme::now().text)).wrap());
                ui.add(egui::Label::new(small(detail)).wrap());
            });
            let label = text.response;
            label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
            widgets::announce(&label, Live::Assertive);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if log.is_some() {
                    let text = "See what happened";
                    let see = widgets::button(ui, text, text);
                    if see.clicked() {
                        self.open_history(log.as_deref(), &see);
                        close = true;
                    }
                }
                if let Some(again) = again {
                    close |= self.again_button(ui, again);
                }
            });
        });
        close
    }

    fn crash_text(&self) -> (String, String) {
        let [Crash { game, end }] = &self.crashes[..] else {
            let names = self.crashes.iter().map(|crash| &*crash.game.character);
            let mut names: Vec<_> = names.collect();
            let title = format!("{} games stopped by themselves", names.len());
            let mut seen = std::collections::HashSet::new();
            names.retain(|name| seen.insert(*name));
            return (title, names.join(", "));
        };
        let after = match end.seconds {
            0..AT_ONCE => "right after the start".to_owned(),
            seconds => format!("{} after the start", duration(seconds)),
        };
        let why = match end.cause {
            Some(Cause::OutOfMemory) => "It ran out of memory.",
            Some(Cause::NoGraphicsCard) => "It found no graphics card that it can use.",
            Some(Cause::GraphicsDriver) => "The graphics driver failed.",
            Some(Cause::Java) => "Java, which it runs on, failed.",
            None if end.seconds < AT_ONCE => self.advice(game.client),
            None => "",
        };
        let title = format!("{} stopped by itself", game.client);
        let detail = format!("{}, {after}. {why}", game.character);
        (title, detail.trim_end().to_owned())
    }

    /// For a game that doesn't get going: what the user changed comes first.
    fn advice(&self, client: &str) -> &'static str {
        let has_command = |c: &Client| c.name() == client;
        if self.prefs.launch_commands.keys().any(has_command) {
            "Check its launch command in Settings."
        } else if self.own_jar().is_some() && client == Client::RuneLite.name() {
            "Check your own RuneLite jar in Settings, or use the official one."
        } else {
            ""
        }
    }
}

/// How far to scroll a log for the keys that were pressed in it.
fn scroll_keys(ui: &Ui, rect: Rect, has_focus: &mut bool) -> Vec2 {
    const STEP: f32 = 54.0;
    let id = ui.make_persistent_id("log");
    let area = ui.interact(rect, id, Sense::focusable_noninteractive());
    let name = "Log. Scroll with the arrow keys, Page Up, Page Down, Home and End";
    area.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    widgets::focus_ring(ui, &area);
    *has_focus = area.has_focus();
    if !*has_focus {
        return Vec2::ZERO;
    }
    let arrows = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, arrows));
    let page = rect.height() - STEP;
    let keys = [
        (Key::ArrowUp, vec2(0.0, STEP)),
        (Key::ArrowDown, vec2(0.0, -STEP)),
        (Key::ArrowLeft, vec2(STEP, 0.0)),
        (Key::ArrowRight, vec2(-STEP, 0.0)),
        (Key::PageUp, vec2(0.0, page)),
        (Key::PageDown, vec2(0.0, -page)),
        (Key::Home, vec2(0.0, f32::MAX / 4.0)),
        (Key::End, vec2(0.0, f32::MIN / 4.0)),
    ];
    let pressed = keys.into_iter().map(|(key, far)| {
        let times = ui.input(|i| i.num_presses(key));
        far * times as f32
    });
    pressed.fold(Vec2::ZERO, |all, one| all + one)
}

/// What is known about the end of a game, and what may help.
fn told(client: Client, end: Option<End>) -> (String, String) {
    let client = client.name();
    let Some(end) = end else {
        return (
            format!("{client} went on without Lodestone"),
            "Lodestone was closed first, so it doesn’t know how this game ended.".into(),
        );
    };
    let played = duration(end.seconds);
    let unsure = match end.ending {
        Ending::Stopped => Some(format!("You stopped {client}")),
        Ending::Normal => Some(format!("{client} was closed")),
        Ending::ByItself => None,
    };
    if let Some(title) = unsure {
        let more = match end.cause {
            Some(Cause::OutOfMemory) => " It ran out of memory before that.",
            _ => "",
        };
        return (title, format!("After {played}.{more}"));
    }
    let (title, why) = match end.cause {
        Some(Cause::OutOfMemory) => (
            format!("{client} ran out of memory"),
            "With many plugins, what it may use can be too little.".to_owned(),
        ),
        Some(Cause::NoGraphicsCard) => (
            format!("{client} found no graphics card"),
            "There was none that it can use. Restart your computer, or install a newer driver for your graphics card.".into(),
        ),
        Some(Cause::GraphicsDriver) => (
            "The graphics driver failed".into(),
            format!("The driver of your graphics card stopped {client}. A newer one often helps."),
        ),
        Some(Cause::Java) => (
            "Java failed".into(),
            format!("{client} runs on it. Java’s own report is at the end of the log."),
        ),
        None => (
            format!("{client} stopped by itself"),
            format!("After {played}. Lodestone doesn’t know why. The end of the log may say more."),
        ),
    };
    (title, why)
}

/// With what somebody who helps wants to know first. Without the character.
pub(super) fn for_others(start: &game_log::Start, log: &str) -> String {
    let how = match start.end {
        Some(end) => {
            let how = match end.ending {
                Ending::ByItself => "stopped by itself",
                Ending::Stopped => "was stopped",
                Ending::Normal => "was closed",
            };
            format!("{how} after {}", duration(end.seconds))
        }
        None => "had no known end".into(),
    };
    let (client, system) = (start.client.name(), std::env::consts::OS);
    let version = env!("CARGO_PKG_VERSION");
    format!("{client} {how}. Lodestone {version}, {system}.\n\n{log}")
}

fn duration(seconds: u64) -> String {
    let (count, what) = match seconds {
        0..60 => (seconds, "second"),
        60..3600 => (seconds / 60, "minute"),
        _ => (seconds / 3600, "hour"),
    };
    let many = if count == 1 { "" } else { "s" };
    format!("{count} {what}{many}")
}

fn ago(start: &game_log::Start) -> String {
    const DAY: u64 = 24 * 60 * 60;
    let ended = start.at + start.end.map_or(0, |end| end.seconds);
    let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    match now.saturating_sub(ended) {
        0..60 => "just now".into(),
        // Shorter than elsewhere, for the narrow list.
        seconds @ 60..3600 => format!("{} min ago", seconds / 60),
        seconds @ 3600..DAY => format!("{} ago", duration(seconds)),
        seconds if seconds < 2 * DAY => "1 day ago".into(),
        seconds => format!("{} days ago", seconds / DAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_keeps_the_lines_that_belong_to_it() {
        let text = "INFO fine\nERROR bad\n\tat there\nCaused by: that\nWARN slow\n# Java\nINFO on";
        let kinds: Vec<_> = lines(text).into_iter().map(|(kind, _)| kind).collect();
        use Kind::{Error, Plain, Warning};
        assert_eq!(kinds, [Plain, Error, Error, Error, Warning, Error, Plain]);
        assert_eq!(lines(&"x".repeat(999))[0].1.len(), LINE);
    }

    #[test]
    fn times_are_in_words() {
        let all = [(1, "1 second"), (59, "59 seconds"), (3599, "59 minutes")];
        for (seconds, text) in all {
            assert_eq!(duration(seconds), text);
        }
        assert_eq!(duration(3 * 3600), "3 hours");
    }
}
