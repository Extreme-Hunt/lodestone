//! Groups: characters that start together, with one click in Quick launch.

use eframe::egui::accesskit::Role;
use eframe::egui::{
    self, Align, Layout, Margin, Rect, ScrollArea, Stroke, Ui, UiBuilder, WidgetInfo, vec2,
};

use super::app::{Dialog, LodestoneApp, StartState};
use super::settings::{dialog, line_above, small};
use super::simple::{plate, row_with_detail};
use super::{surface, theme, widgets};
use crate::clients::Client;
use crate::preferences::{Group, Start};

/// Who of a group does what.
#[derive(Debug, Default, PartialEq)]
struct Now {
    /// Can be started.
    ready: Vec<Start>,
    /// In the line to start, or the first of it.
    starting: usize,
    /// By the numbers of their games. One that stops isn't among them.
    playing: Vec<u64>,
    stopping: usize,
    /// The accounts that have to sign in again.
    signed_out: Vec<String>,
}

/// The one button of a group.
#[derive(Debug, PartialEq)]
enum Action {
    Start,
    Stop,
    Nothing,
}

impl Now {
    fn action(&self) -> (Action, String) {
        let (ready, playing) = (self.ready.len(), self.playing.len());
        let all = ready + self.starting + playing + self.stopping;
        if self.starting > 0 {
            let text = format!("Starting {} of {all}…", all - self.starting - ready + 1);
            return (Action::Nothing, text);
        }
        if self.stopping > 0 {
            return (Action::Nothing, "Stopping…".into());
        }
        match (ready, playing) {
            (0, 0) => (Action::Nothing, "Start".into()),
            (1, 0) => (Action::Start, "Start".into()),
            (_, 0) => (Action::Start, format!("Start all {ready}")),
            (0, 1) => (Action::Stop, "Stop game".into()),
            (0, _) => (Action::Stop, format!("Stop all {playing}")),
            _ => (Action::Start, format!("Start {ready} more")),
        }
    }
}

/// The group in the window for making or changing one.
#[derive(Default)]
pub(super) struct GroupDraft {
    /// Its place in the list, unless it is new.
    at: Option<usize>,
    group: Group,
    /// What it is called without a name.
    otherwise: String,
    asks_to_delete: bool,
    /// The button that was used is gone; another one gets the keyboard.
    gives_keyboard: bool,
}

const SIZE: egui::Vec2 = vec2(720.0, 600.0);
const BOTTOM: f32 = 64.0;
const NAME_LENGTH: usize = 40;

impl LodestoneApp {
    fn group_now(&self, group: &Group) -> Now {
        let mut now = Now::default();
        for start in &group.starts {
            let account = self.accounts.iter().find(|a| a.sub == start.sub);
            let Some(account) = account.filter(|_| start.client.exists()) else {
                continue;
            };
            let client = start.client.name();
            let game = self
                .running
                .iter()
                .find(|g| g.character_id == start.character_id && g.client == client);
            let is_known = |id: &str| account.characters.iter().any(|c| c.account_id == id);
            if let Some(game) = game {
                match game.stopping {
                    true => now.stopping += 1,
                    false => now.playing.push(game.id),
                }
            } else if self.start_state(start) != StartState::Ready {
                now.starting += 1;
            } else if account.needs_sign_in {
                if !now.signed_out.contains(&account.nickname) {
                    now.signed_out.push(account.nickname.clone());
                }
            } else if is_known(&start.character_id) {
                now.ready.push(start.clone());
            }
        }
        now
    }

    /// Below the name of a group.
    fn group_detail(&self, group: &Group, now: &Now) -> (String, egui::Color32) {
        if now.starting > 0 {
            return ("One after the other".into(), theme::now().weak_text);
        }
        match now.signed_out.as_slice() {
            [] => {}
            [one] => return (format!("{one} has to sign in again"), theme::now().warn),
            several => {
                let text = format!("{} accounts have to sign in again", several.len());
                return (text, theme::now().warn);
            }
        }
        let count = now.playing.len();
        if count > 0 {
            let text = format!("{count} of {} running", group.starts.len());
            return (text, theme::now().good);
        }
        let all = self.accounts.iter().flat_map(|a| &a.characters);
        let all: Vec<_> = all.collect();
        let names = group.starts.iter().filter_map(|start| {
            let who = all.iter().find(|c| c.account_id == start.character_id)?;
            Some(who.name())
        });
        let text = listed(&names.collect::<Vec<_>>());
        (text, theme::now().weak_text)
    }

    /// The lines at the top of Quick launch.
    pub(super) fn groups(&mut self, ui: &mut Ui) {
        for (at, group) in self.prefs.groups.clone().into_iter().enumerate() {
            plate(ui, |ui| self.group_row(ui, at, &group));
        }
    }

    fn group_row(&mut self, ui: &mut Ui, at: usize, group: &Group) {
        if self.asked_to_stop.as_ref().and_then(|asked| asked.group) == Some(at) {
            return self.stop_row(ui);
        }
        let now = self.group_now(group);
        let (action, text) = now.action();
        let (detail, color) = self.group_detail(group, &now);
        let name = &group.name;
        let detail = [detail];
        let detail = Some((&detail[..], color, 0.0));
        row_with_detail(ui, name, theme::now().gold, detail, |ui| {
            let works = match action {
                Action::Start => self.can_start(),
                Action::Stop => true,
                Action::Nothing => false,
            };
            let spoken = format!("{name}: {text}");
            let main = widgets::only_when(ui, works, |ui| match action {
                Action::Stop => widgets::quiet_button(ui, &text, &spoken),
                _ => widgets::button(ui, &text, &spoken),
            });
            if works && main.clicked() && !self.is_second_click(ui) {
                match action {
                    Action::Stop => self.ask_to_stop_group(ui, at, now.playing.clone(), &main),
                    _ => now
                        .ready
                        .iter()
                        .cloned()
                        .for_each(|start| self.start(start)),
                }
            }
            let change = widgets::quiet_button(ui, "Change", &format!("Change {name}"));
            if change.clicked() {
                let mut group = group.clone();
                // Only what the window shows.
                let all = self.accounts.iter();
                let all: Vec<_> = all.map(|a| (&a.sub, &a.characters)).collect();
                group.starts.retain(|start| {
                    let mut of_account = all.iter().filter(|(sub, _)| **sub == start.sub);
                    of_account.any(|(_, all)| {
                        let mut ids = all.iter().map(|c| &c.account_id);
                        ids.any(|id| *id == start.character_id)
                    })
                });
                self.group_draft = GroupDraft {
                    at: Some(at),
                    group,
                    otherwise: name.clone(),
                    ..Default::default()
                };
                self.open_dialog(Dialog::Group, &change, change.id);
            }
        });
    }

    /// Below everything else. With one character there is nothing to group.
    pub(super) fn make_group(&mut self, ui: &mut Ui) {
        let characters = self.accounts.iter().map(|a| a.characters.len());
        if characters.sum::<usize>() < 2 {
            return;
        }
        let text = match self.prefs.groups.len() {
            0 => "Make a group",
            _ => "Make another group",
        };
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            let make = widgets::quiet_button(ui, text, text);
            let about = "Starts several characters with one click";
            if make.clone().on_hover_text(about).clicked() {
                let names = self.prefs.groups.iter().map(|group| &group.name);
                let names: Vec<_> = names.collect();
                let mut all = (1..).map(|n| format!("Group {n}"));
                let free = all.find(|name| !names.contains(&name));
                let name = free.unwrap_or_default();
                self.group_draft = GroupDraft {
                    at: None,
                    group: Group {
                        name: name.clone(),
                        starts: vec![],
                    },
                    otherwise: name,
                    ..Default::default()
                };
                self.open_dialog(Dialog::Group, &make, make.id);
            }
        });
    }

    pub(super) fn group_dialog(&mut self, ctx: &egui::Context) {
        let title = match self.group_draft.at {
            Some(_) => "Change group",
            None => "Make a group",
        };
        let take_keyboard = std::mem::take(&mut self.focus_dialog);
        let mut done = false;
        let close = dialog(ctx, title, SIZE, take_keyboard, |ui, rect| {
            let (above, below) = rect.split_top_bottom_at_y(rect.bottom() - BOTTOM);
            ui.scope_builder(UiBuilder::new().max_rect(above), |ui| {
                ScrollArea::vertical()
                    .auto_shrink(false)
                    .content_margin(Margin::symmetric(22, 18))
                    .show(ui, |ui| self.group_form(ui));
            });
            let line = Stroke::new(1.0, theme::now().field_stroke);
            ui.painter().hline(below.x_range(), below.top(), line);
            done = self.group_buttons(ui, below.shrink2(vec2(22.0, 12.0)));
        });
        if !close && !done {
            self.dialog = Some(Dialog::Group);
        }
    }

    fn group_form(&mut self, ui: &mut Ui) {
        let label = ui.label("Name");
        ui.add_space(4.0);
        let name = egui::TextEdit::singleline(&mut self.group_draft.group.name)
            .char_limit(NAME_LENGTH)
            .desired_width(f32::INFINITY)
            .frame(widgets::field_frame(theme::now().field_stroke));
        let field = ui.add(name).labelled_by(label.id);
        widgets::focus_ring(ui, &field);
        ui.add_space(14.0);
        ui.label("Who starts, and with what");
        let order =
            "They start one after the other, in this order. Who is already playing is skipped.";
        ui.label(small(order));
        for account in self.accounts.clone() {
            for character in &account.characters {
                line_above(ui);
                let starts = &mut self.group_draft.group.starts;
                let at = starts.iter().position(|start| {
                    start.sub == account.sub && start.character_id == character.account_id
                });
                let who = format!("{} ({})", character.name(), account.nickname);
                if widgets::checkbox(ui, at.is_some(), &who).clicked() {
                    match at {
                        Some(at) => _ = starts.remove(at),
                        None => starts.push(Start {
                            client: self.prefs.client(crate::feeds::Game::OldSchool),
                            sub: account.sub.clone(),
                            character_id: character.account_id.clone(),
                        }),
                    }
                    continue;
                }
                if let Some(at) = at {
                    client_choice(ui, character.name(), &mut starts[at].client);
                    ui.add_space(6.0);
                }
            }
        }
    }

    /// Returns whether the window is done.
    fn group_buttons(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        let mut done = false;
        let layout = Layout::right_to_left(Align::Center);
        ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let gives_keyboard = std::mem::take(&mut self.group_draft.gives_keyboard);
            if self.group_draft.asks_to_delete {
                let (delete, keep) = widgets::two_buttons(ui, "Delete", "Keep it");
                if delete.clicked() {
                    if let Some(at) = self.group_draft.at {
                        self.prefs.groups.remove(at);
                        self.groups_changed();
                    }
                    done = true;
                }
                if gives_keyboard {
                    keep.request_focus();
                }
                if keep.clicked() {
                    self.group_draft.asks_to_delete = false;
                    self.group_draft.gives_keyboard = keep.has_focus();
                }
                let text = format!("Delete {}?", self.group_draft.otherwise);
                ui.add(egui::Label::new(text).truncate());
                return;
            }
            let count = self.group_draft.group.starts.len();
            let text = match count {
                0 => "Save".to_owned(),
                1 => "Save, with 1 character".to_owned(),
                _ => format!("Save, with {count} characters"),
            };
            let save = widgets::only_when(ui, count > 0, |ui| widgets::button(ui, &text, &text));
            if save.clicked() && count > 0 {
                self.save_group();
                done = true;
            }
            done |= widgets::quiet_button(ui, "Cancel", "Cancel").clicked();
            if self.group_draft.at.is_some() {
                let left = ui.available_rect_before_wrap();
                let layout = Layout::left_to_right(Align::Center);
                ui.scope_builder(UiBuilder::new().max_rect(left).layout(layout), |ui| {
                    let delete = widgets::quiet_button(ui, "Delete group", "Delete group");
                    if gives_keyboard {
                        delete.request_focus();
                    }
                    if delete.clicked() {
                        self.group_draft.asks_to_delete = true;
                        self.group_draft.gives_keyboard = delete.has_focus();
                    }
                });
            }
        });
        done
    }

    fn save_group(&mut self) {
        let draft = std::mem::take(&mut self.group_draft);
        let mut group = draft.group;
        group.name = group.name.trim().to_owned();
        if group.name.is_empty() {
            group.name = draft.otherwise;
        }
        // In the order of the list that the user sees.
        let all = self.accounts.iter().flat_map(|a| &a.characters);
        let all: Vec<_> = all.map(|c| c.account_id.as_str()).collect();
        let place = |start: &Start| all.iter().position(|id| *id == start.character_id);
        group
            .starts
            .sort_by_key(|start| place(start).unwrap_or(usize::MAX));
        match draft.at.and_then(|at| self.prefs.groups.get_mut(at)) {
            Some(before) => *before = group,
            None => self.prefs.groups.push(group),
        }
        self.groups_changed();
    }

    fn groups_changed(&mut self) {
        // It can be in the line of a group that is gone.
        self.asked_to_stop = None;
        self.save_preferences();
    }
}

/// "A, B and C".
pub(super) fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [all @ .., last] => format!("{} and {last}", all.join(", ")),
    }
}

/// The clients next to each other, below the character.
fn client_choice(ui: &mut Ui, character: &str, now: &mut Client) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.add_space(35.0);
        for client in Client::ALL.into_iter().filter(|client| client.exists()) {
            let font = theme::semibold(15.0);
            let text = widgets::lines(ui, client.name(), font, theme::now().text, f32::INFINITY, 1);
            let size = vec2(text.size().x + 24.0, 34.0);
            let (rect, response) = ui.allocate_exact_size(size, widgets::clicks(true));
            let spoken = format!("{character}: {}", client.name());
            response.widget_info(|| WidgetInfo::labeled(Role::RadioButton, true, &spoken));
            widgets::chosen(&response, Role::RadioButton, client == *now);
            let color = surface::choice(ui.painter(), rect, client == *now, response.hovered());
            let at = rect.center() - text.size() / 2.0;
            ui.painter()
                .galley_with_override_text_color(at, text, color);
            widgets::focus_ring(ui, &response);
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *now = client;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_says_what_it_does() {
        let start = Start {
            client: Client::RuneLite,
            sub: "u1".into(),
            character_id: "a".into(),
        };
        let now = |ready, starting, playing: u64, stopping| Now {
            ready: vec![start.clone(); ready],
            starting,
            playing: (0..playing).collect(),
            stopping,
            signed_out: vec![],
        };
        for (now, action, text) in [
            (now(3, 0, 0, 0), Action::Start, "Start all 3"),
            (now(1, 0, 0, 0), Action::Start, "Start"),
            (now(1, 0, 2, 0), Action::Start, "Start 1 more"),
            (now(0, 3, 0, 0), Action::Nothing, "Starting 1 of 3…"),
            (now(0, 2, 1, 0), Action::Nothing, "Starting 2 of 3…"),
            (now(0, 0, 3, 0), Action::Stop, "Stop all 3"),
            (now(0, 0, 1, 0), Action::Stop, "Stop game"),
            (now(0, 0, 1, 2), Action::Nothing, "Stopping…"),
            (now(0, 0, 0, 0), Action::Nothing, "Start"),
        ] {
            assert_eq!(now.action(), (action, text.to_owned()));
        }
    }

    #[test]
    fn names_are_listed_as_in_a_sentence() {
        assert_eq!(listed(&["A"]), "A");
        assert_eq!(listed(&["A", "B"]), "A and B");
        assert_eq!(listed(&["A", "B", "C"]), "A, B and C");
    }
}
