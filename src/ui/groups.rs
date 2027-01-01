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
use crate::clients::rs3::World;
use crate::preferences::{Group, Start};

/// Who of a group does what.
#[derive(Debug, Default, PartialEq)]
struct Now {
    /// Can be started.
    ready: Vec<Start>,
    /// In the line to start, or the first of it.
    starting: usize,
    playing: usize,
    /// The numbers of their games. Somebody can play twice.
    games: Vec<u64>,
    /// Without any other game.
    stopping: usize,
    /// The accounts that have to sign in again, and how many characters that is.
    signed_out: (Vec<String>, usize),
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
        let (ready, playing) = (self.ready.len(), self.playing);
        let all = ready + self.starting + playing + self.stopping;
        match (ready, playing) {
            (0, _) if self.starting > 0 => {
                let text = format!("Starting {} of {all}…", all - self.starting + 1);
                (Action::Nothing, text)
            }
            (0, 0) if self.stopping > 0 => (Action::Nothing, "Stopping…".into()),
            (0, 0) => (Action::Nothing, "Start".into()),
            (0, 1) => (Action::Stop, "Stop game".into()),
            (0, _) => (Action::Stop, format!("Stop all {playing}")),
            _ if ready < all => (Action::Start, format!("Start {ready} more")),
            (1, _) => (Action::Start, "Start".into()),
            _ => (Action::Start, format!("Start all {ready}")),
        }
    }

    /// Without those that can't start here at all.
    fn all(&self) -> usize {
        self.ready.len() + self.starting + self.playing + self.stopping + self.signed_out.1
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
    /// How many groups there were when the window opened.
    count: usize,
    /// The button that was used is gone; another one gets the keyboard.
    gives_keyboard: bool,
}

/// Takes out who is on an account that doesn't stay, also in the window that is
/// open.
pub(super) fn forget(
    groups: &mut Vec<Group>,
    draft: &mut GroupDraft,
    stays: impl Fn(&str) -> bool,
) {
    draft.group.starts.retain(|start| stays(&start.sub));
    for group in groups.iter_mut() {
        group.starts.retain(|start| stays(&start.sub));
    }
    let is_empty = |group: &Group| group.starts.is_empty();
    draft.at = draft.at.filter(|at| *at < groups.len()).and_then(|at| {
        let gone = groups[..at].iter().filter(|group| is_empty(group)).count();
        // Without its own group, saving makes a new one.
        (!is_empty(&groups[at])).then_some(at - gone)
    });
    groups.retain(|group| !is_empty(group));
}

const SIZE: egui::Vec2 = vec2(720.0, 600.0);
const BOTTOM: f32 = 64.0;
const NAME_LENGTH: usize = 40;

impl LodestoneApp {
    fn group_now(&self, group: &Group) -> Now {
        let mut now = Now::default();
        for start in self.in_order(&group.starts) {
            let account = self.accounts.iter().find(|a| a.sub == start.sub);
            let Some(account) = account.filter(|_| start.client.exists()) else {
                continue;
            };
            let client = start.client.name();
            let all = self.running.iter();
            let games = all.filter(|g| g.character_id == start.character_id && g.client == client);
            let (stopping, playing): (Vec<_>, Vec<_>) = games.partition(|game| game.stopping);
            let is_known = |id: &str| account.characters.iter().any(|c| c.account_id == id);
            if !playing.is_empty() {
                now.playing += 1;
                now.games.extend(playing.iter().map(|game| game.id));
            } else if !stopping.is_empty() {
                now.stopping += 1;
            } else if self.start_state(&start) != StartState::Ready {
                now.starting += 1;
            } else if account.needs_sign_in {
                let (names, count) = &mut now.signed_out;
                *count += 1;
                if !names.contains(&account.nickname) {
                    names.push(account.nickname.clone());
                }
            } else if is_known(&start.character_id) {
                now.ready.push(start);
            }
        }
        now
    }

    /// As in the list that the user sees, which can have changed since.
    pub(super) fn in_order(&self, starts: &[Start]) -> Vec<Start> {
        let all = self.accounts.iter().flat_map(|a| &a.characters);
        let all: Vec<_> = all.map(|c| c.account_id.as_str()).collect();
        let place = |start: &Start| all.iter().position(|id| *id == start.character_id);
        let mut starts = starts.to_vec();
        starts.sort_by_key(|start| place(start).unwrap_or(usize::MAX));
        starts
    }

    /// Below the name of a group: the first of these that fits.
    fn group_detail(&self, group: &Group, now: &Now) -> (Vec<String>, egui::Color32) {
        let (weak, warn) = (theme::now().weak_text, theme::now().warn);
        if now.all() == 0 {
            return (vec!["Nobody in it can start here".into()], warn);
        }
        if now.starting > 0 {
            return (vec!["One after the other".into()], weak);
        }
        match now.signed_out.0.as_slice() {
            [] => {}
            [one] => return (vec![format!("{one} has to sign in again")], warn),
            several => {
                let text = format!("{} accounts have to sign in again", several.len());
                return (vec![text], warn);
            }
        }
        if now.playing > 0 {
            let text = format!("{} of {} running", now.playing, now.all());
            return (vec![text], theme::now().good);
        }
        let all: Vec<_> = self.accounts.iter().flat_map(|a| &a.characters).collect();
        let starts = self.in_order(&group.starts);
        let names = starts.iter().filter_map(|start| {
            let who = all.iter().find(|c| c.account_id == start.character_id)?;
            Some(who.name())
        });
        let names = listed(&names.collect::<Vec<_>>());
        (vec![names, format!("{} characters", now.all())], weak)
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
            if works && main.clicked() && !self.is_second_click(ui.ctx()) {
                match action {
                    Action::Stop => self.ask_to_stop_group(ui, at, now.games.clone(), &main),
                    _ => self.start_all(now.ready),
                }
            }
            let change = widgets::quiet_button(ui, "Change", &format!("Change {name}"));
            if change.clicked() {
                self.group_draft = GroupDraft {
                    at: Some(at),
                    group: group.clone(),
                    otherwise: name.clone(),
                    count: self.prefs.groups.len(),
                    ..Default::default()
                };
                self.remember_click(ui.ctx());
                self.open_dialog(Dialog::Group, &change, change.id);
            }
        });
    }

    /// Below everything else. With one character there is nothing to group.
    pub(super) fn make_group(&mut self, ui: &mut Ui) {
        let characters = self.accounts.iter().map(|a| a.characters.len());
        if characters.sum::<usize>() < 2 {
            self.keyboard_to_groups = false;
            return;
        }
        let text = match self.prefs.groups.len() {
            0 => "Make a group",
            _ => "Make another group",
        };
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            let make = widgets::quiet_button(ui, text, text);
            if self.keyboard_to_groups && ui.memory(|m| m.top_modal_layer()).is_none() {
                self.keyboard_to_groups = false;
                make.request_focus();
            }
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
                    count: self.prefs.groups.len(),
                    ..Default::default()
                };
                self.remember_click(ui.ctx());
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
        let before = self.group_draft.count;
        // The second click of two was for what was here before.
        let is_second = self.is_second_click(ctx);
        let mut done = false;
        let close = dialog(ctx, title, SIZE, take_keyboard, |ui, rect| {
            if is_second {
                ui.disable();
            }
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
        if (!close || is_second) && !done {
            self.dialog = Some(Dialog::Group);
            return;
        }
        // The second click of two would start what is behind the window.
        self.remember_click(ctx);
        // With another number of lines, the button that opened it is gone or
        // somewhere else.
        if self.prefs.groups.len() != before && self.opened_from.take().is_some() {
            self.keyboard_to_groups = true;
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
                            world: World::Live,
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
        let is_shown = |start: &Start| {
            let mut all = self.accounts.iter().filter(|a| a.sub == start.sub);
            all.any(|a| {
                a.characters
                    .iter()
                    .any(|c| c.account_id == start.character_id)
            })
        };
        let starts = &self.group_draft.group.starts;
        // They can come back, such as when Jagex's list is complete again.
        let gone: Vec<_> = starts.iter().filter(|s| !is_shown(s)).cloned().collect();
        for start in gone {
            line_above(ui);
            if widgets::checkbox(ui, true, "A character that isn’t in your list now").clicked() {
                self.group_draft.group.starts.retain(|one| *one != start);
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
                    let at = self.group_draft.at;
                    if let Some(at) = at.filter(|at| *at < self.prefs.groups.len()) {
                        self.prefs.groups.remove(at);
                        self.groups_changed();
                    }
                    done = true;
                }
                if gives_keyboard {
                    keep.request_focus();
                }
                if keep.clicked() {
                    self.remember_click(ui.ctx());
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
                        self.remember_click(ui.ctx());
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
        group.starts = self.in_order(&group.starts);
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
            world: World::Live,
        };
        let now = |ready, starting, playing, stopping| Now {
            ready: vec![start.clone(); ready],
            starting,
            playing,
            stopping,
            ..Now::default()
        };
        for (now, action, text) in [
            (now(3, 0, 0, 0), Action::Start, "Start all 3"),
            (now(1, 0, 0, 0), Action::Start, "Start"),
            (now(1, 0, 2, 0), Action::Start, "Start 1 more"),
            (now(0, 3, 0, 0), Action::Nothing, "Starting 1 of 3…"),
            (now(0, 2, 1, 0), Action::Nothing, "Starting 2 of 3…"),
            (now(0, 0, 3, 0), Action::Stop, "Stop all 3"),
            (now(0, 0, 1, 0), Action::Stop, "Stop game"),
            (now(0, 0, 1, 2), Action::Stop, "Stop game"),
            (now(0, 0, 0, 2), Action::Nothing, "Stopping…"),
            // One was started alone.
            (now(2, 1, 0, 0), Action::Start, "Start 2 more"),
            (now(0, 0, 0, 0), Action::Nothing, "Start"),
        ] {
            assert_eq!(now.action(), (action, text.to_owned()));
        }
        // Who has to sign in again is in the group too.
        let mut now = now(1, 1, 1, 1);
        now.signed_out.1 = 2;
        assert_eq!(now.all(), 6);
    }

    #[test]
    fn names_are_listed_as_in_a_sentence() {
        assert_eq!(listed(&["A"]), "A");
        assert_eq!(listed(&["A", "B"]), "A and B");
        assert_eq!(listed(&["A", "B", "C"]), "A, B and C");
    }
}
