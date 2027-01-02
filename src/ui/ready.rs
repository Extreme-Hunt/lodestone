//! Game updates that are downloaded before the user presses Play.

use std::collections::BTreeMap;

use eframe::egui::accesskit::Live;
use eframe::egui::{RichText, Ui, vec2};

use super::app::{Download, LodestoneApp, Task};
use super::settings::{entry, small};
use super::{stray, theme, widgets};
use crate::clients::Client;
use crate::clients::ahead::{State, Stopper};
use crate::controller::Command;

#[derive(Default)]
pub(super) struct Ready {
    states: BTreeMap<Client, State>,
    /// The day on which the last one was downloaded.
    new: BTreeMap<Client, i64>,
    stopper: Stopper,
    /// What the worker has to do next is about this one.
    wanted: Option<Client>,
}

impl Ready {
    pub(super) fn new(stopper: Stopper) -> Self {
        Self {
            stopper,
            ..Self::default()
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        let is_busy = |s: &State| matches!(s, State::Checking | State::Downloading(_));
        self.states.values().any(is_busy)
    }

    fn state(&self, client: Client) -> Option<State> {
        self.states.get(&client).copied()
    }
}

/// The user keeps an own RuneLite.app up to date.
fn looked_for(has_own_runelite: bool) -> Vec<Client> {
    let mut all = vec![Client::RuneLite, Client::RuneScape, Client::OldSchool];
    all.retain(|c| c.exists() && !(has_own_runelite && *c == Client::RuneLite));
    all
}

fn client_of(command: &Command) -> Option<Client> {
    match command {
        // That one starts as it is.
        Command::LaunchRuneLite { jar: Some(_), .. } => None,
        Command::LaunchRuneLite { .. } | Command::ConfigureRuneLite => Some(Client::RuneLite),
        Command::LaunchRs3 { .. } | Command::UpdateRs3 => Some(Client::RuneScape),
        Command::LaunchOldSchool { .. } | Command::UpdateOldSchool => Some(Client::OldSchool),
        _ => None,
    }
}

impl LodestoneApp {
    /// The worker does one thing at a time. What it downloads for `command`
    /// goes on, and anything else stops.
    pub(super) fn make_room(&mut self, command: &Command) {
        self.ready.wanted = client_of(command);
        self.ready.stopper.make_room(self.ready.wanted);
        let states = self.ready.states.clone();
        for (client, state) in states {
            self.show_wanted(client, state);
        }
    }

    pub(super) fn take_ready(&mut self, client: Client, state: State) {
        self.ready.states.insert(client, state);
        if state == (State::Newest { new: true }) {
            self.ready.new.insert(client, (self.today)());
        }
        if self.task.is_some() {
            self.show_wanted(client, state);
        }
    }

    /// The download that the user waits for.
    fn show_wanted(&mut self, client: Client, state: State) {
        if self.ready.wanted == Some(client) {
            self.download = match state {
                State::Downloading(part) => Some(Download::new(part)),
                _ => None,
            };
        }
    }

    /// Without a task: the window stays as it is.
    fn tell_worker(&mut self, command: Command) {
        if self.commands.send(command).is_err() {
            self.stop_without_worker();
        }
    }

    fn can_get_ready(&self) -> bool {
        self.can_act() && !self.ready.is_busy()
    }

    /// For the page General.
    pub(super) fn updates_ahead(&mut self, ui: &mut Ui) {
        let text = "Download game updates ahead of time";
        if widgets::checkbox(ui, self.prefs.updates_ahead, text).clicked() {
            self.prefs.updates_ahead ^= true;
            self.save_preferences();
            self.ready.stopper.switch_off(!self.prefs.updates_ahead);
            self.tell_worker(Command::KeepReady(self.prefs.updates_ahead));
        }
        let about = "Lodestone looks for them while it’s open, so Play starts at once. It waits while you play.";
        ui.label(small(about));
        ui.add_space(12.0);
        entry(
            ui,
            "Game updates",
            "HDOS looks for its own when it starts.",
            |ui| {
                let clients = looked_for(self.runelite_app.is_some());
                let has_any = clients.into_iter().any(|c| self.is_there(c));
                widgets::only_when(ui, has_any && self.can_get_ready(), |ui| {
                    if widgets::quiet_button(ui, "Check now", "Check for game updates now")
                        .clicked()
                    {
                        self.tell_worker(Command::GetReady(None));
                    }
                });
            },
        );
        for client in looked_for(self.runelite_app.is_some()) {
            self.ready_line(ui, client);
        }
    }

    fn is_there(&self, client: Client) -> bool {
        match client {
            Client::RuneLite => self.runelite_version.is_some(),
            Client::RuneScape => self.rs3_version.is_some(),
            _ => self.old_school_version.is_some(),
        }
    }

    fn ready_line(&mut self, ui: &mut Ui, client: Client) {
        let name = match client {
            Client::OldSchool => "Official Old School client",
            _ => client.name(),
        };
        let is_there = self.is_there(client);
        let state = self.ready.state(client);
        let size = vec2(ui.available_width(), widgets::ROW + 4.0);
        ui.allocate_ui(size, |ui| {
            egui_sides(
                ui,
                |ui| {
                    ui.label(name);
                },
                |ui| {
                    let button = match state {
                        Some(State::Downloading(_)) => Some(("Pause", "Pause the download of")),
                        Some(State::Checking) => None,
                        Some(State::Paused) => Some(("Continue", "Continue the download of")),
                        _ if !is_there => Some(("Install", "Install")),
                        Some(State::Failed) => Some(("Try again", "Try again to update")),
                        _ => None,
                    };
                    if let Some((text, spoken)) = button {
                        let spoken = format!("{spoken} {name}");
                        let works = text == "Pause" || self.can_get_ready();
                        widgets::only_when(ui, works, |ui| {
                            if !widgets::quiet_button(ui, text, &spoken).clicked() {
                                return;
                            }
                            stray::after_click(ui.ctx());
                            if text == "Pause" {
                                self.ready.stopper.pause(client);
                            } else {
                                self.tell_worker(Command::GetReady(Some(client)));
                            }
                        });
                    }
                    let (text, color) = self.ready_text(client, state, is_there);
                    let shown =
                        ui.label(RichText::new(text).font(theme::regular(14.0)).color(color));
                    // Not every percent.
                    if !matches!(state, Some(State::Downloading(_))) {
                        widgets::announce(&shown, Live::Polite);
                    }
                },
            );
        });
    }

    fn ready_text(
        &self,
        client: Client,
        state: Option<State>,
        is_there: bool,
    ) -> (String, eframe::egui::Color32) {
        let now = theme::now();
        let (text, color) = match state {
            Some(State::Checking) => ("Checking…".into(), now.weak_text),
            Some(State::Downloading(part)) => {
                (format!("Downloading, {:.0}%", part * 100.0), now.gold)
            }
            Some(State::Paused) => ("Paused".into(), now.weak_text),
            Some(State::Later) if is_there && self.prefs.updates_ahead => {
                let text = match self.running.is_empty() {
                    true => "Waits until Lodestone is free",
                    false => "Goes on when you stop playing",
                };
                (text.into(), now.weak_text)
            }
            Some(State::Later) => ("Stopped".into(), now.weak_text),
            Some(State::Failed) => ("Couldn’t get the newest version".into(), now.warn),
            _ if !is_there => ("Not installed".into(), now.weak_text),
            Some(State::Newest { .. }) => {
                let at = self.ready.new.get(&client);
                let text = match at == Some(&(self.today)()) {
                    true => "Newest version, downloaded today",
                    false => "Newest version",
                };
                (text.into(), now.good)
            }
            None => ("Not checked yet".into(), now.weak_text),
        };
        (text, color)
    }

    /// Below Play. Keeps its space, so that nothing moves.
    pub(super) fn ready_note(&self, ui: &mut Ui, client: Option<Client>) {
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), 20.0),
            eframe::egui::Sense::hover(),
        );
        // Play says it itself then.
        let is_starting = matches!(self.task, Some(Task::Launch(_)));
        let Some(client) = client.filter(|_| !is_starting) else {
            return;
        };
        let has_own =
            client == Client::RuneLite && (self.runelite_app.is_some() || self.own_jar().is_some());
        let text = match self.ready.state(client) {
            Some(State::Newest { .. }) if !has_own => "Newest version is ready".to_owned(),
            Some(State::Downloading(part)) if !has_own => {
                format!("Downloading the update, {:.0}%", part * 100.0)
            }
            _ => return,
        };
        ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.label(small(text));
        });
    }
}

fn egui_sides(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    eframe::egui::Sides::new()
        .height(widgets::ROW)
        .show(ui, left, right);
}
