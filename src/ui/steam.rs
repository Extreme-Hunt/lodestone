//! Lodestone in the user's Steam library.

use eframe::egui::Ui;

use super::app::LodestoneApp;
use super::settings::entry;
use super::widgets;
use crate::feeds::loader::{Got, Want};
use crate::log;
use crate::steam::SteamError;

impl LodestoneApp {
    pub(super) fn take_steam(&mut self, want: &Want, got: Option<Got>) {
        let Some(Got::Steam { has_us, result }) = got else {
            return;
        };
        self.in_steam = has_us;
        match (want, result) {
            (Want::SetSteam(true), Ok(())) => self.say("Added to Steam"),
            (Want::SetSteam(_), Ok(())) => self.say("Removed from Steam"),
            (_, Ok(())) => {}
            (_, Err(SteamError::Io(e))) => {
                log::note("changing Steam's list of games", &e);
                self.error("Couldn’t change Steam’s list of games. Try again.");
            }
            (_, Err(e)) => self.error(format!("{e}.")),
        }
    }

    /// Only when somebody uses Steam here.
    pub(super) fn steam_entry(&mut self, ui: &mut Ui) {
        let Some(has_us) = self.in_steam else {
            return;
        };
        let (title, detail, button) = if has_us {
            (
                "Lodestone is in your Steam library",
                "Open Steam to see it.",
                "Remove from Steam",
            )
        } else {
            (
                "Add Lodestone to Steam",
                "Then you can open it from your Steam library, also on a Steam Deck. Close Steam first.",
                "Add to Steam",
            )
        };
        entry(ui, title, detail, |ui| {
            let button = widgets::quiet_button(ui, button, button);
            // The other button comes in the same place.
            if button.clicked() && !self.is_second_click(ui.ctx()) {
                self.remember_click(ui.ctx());
                self.loader.ask(Want::SetSteam(!has_us));
            }
        });
    }
}
