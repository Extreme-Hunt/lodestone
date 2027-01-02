//! Clearing what RuneScape downloaded.

use eframe::egui::Ui;

use super::app::LodestoneApp;
use super::settings::{entry, line_above, small};
use super::{theme, widgets};
use crate::clients::Client;
use crate::feeds::loader::{Got, Want};

#[derive(Default)]
pub(super) struct GameFiles {
    /// In bytes.
    size: u64,
    asks: bool,
    is_clearing: bool,
    /// The next button of these gets the keyboard.
    gives_keyboard: bool,
}

impl GameFiles {
    /// With the settings.
    pub fn close(&mut self) {
        self.asks = false;
        self.gives_keyboard = false;
    }
}

/// As the system shows it for files: "14.2 GB", "350 MB".
fn size_text(bytes: u64) -> String {
    let unit = if cfg!(windows) { 1024.0 } else { 1000.0 };
    let megabytes = bytes as f64 / unit / unit;
    if megabytes >= unit {
        format!("{:.1} GB", megabytes / unit)
    } else {
        format!("{} MB", megabytes.ceil())
    }
}

impl LodestoneApp {
    pub(super) fn take_game_files(&mut self, got: Option<Got>) {
        match got {
            Some(Got::GameFiles(size)) => self.game_files.size = size,
            Some(Got::Cleared { left, result }) => {
                let before = std::mem::replace(&mut self.game_files.size, left);
                self.game_files.is_clearing = false;
                match result {
                    Ok(true) => {
                        let size = size_text(before.saturating_sub(left));
                        self.say(format!("Cleared {size} of RuneScape’s files"));
                    }
                    Ok(false) => self.error("RuneScape is still open. Close it and try again."),
                    // Which one is in the log.
                    Err(_) => self.error(
                        "Couldn’t clear all of RuneScape’s files. Close RuneScape and try again.",
                    ),
                }
            }
            _ => self.game_files.is_clearing = false,
        }
    }

    /// Only when there are some.
    pub(super) fn game_files_entry(&mut self, ui: &mut Ui) {
        let files = &self.game_files;
        if files.size == 0 && !files.is_clearing {
            return;
        }
        let size = size_text(files.size);
        let name = Client::RuneScape.name();
        let is_open = self.running.iter().any(|game| game.client == name);
        let is_starting = self.starts.iter().any(|s| s.client == Client::RuneScape);
        let detail = match (files.is_clearing, is_open) {
            (true, _) => "Clearing…".to_owned(),
            (_, true) => format!("{size}. Close RuneScape to clear them."),
            _ => size.clone(),
        };
        let works = !files.is_clearing && !is_open && !is_starting;
        if files.asks && works {
            self.ask_to_clear(ui, &size);
            return;
        }
        // Started from the tray, for example.
        self.game_files.asks = false;
        entry(ui, "Downloaded game files", &detail, |ui| {
            widgets::only_when(ui, works, |ui| {
                let spoken = "Clear the downloaded files of RuneScape";
                let clear = widgets::quiet_button(ui, "Clear…", spoken);
                let is_free = ui.memory(|memory| memory.focused().is_none());
                if works && std::mem::take(&mut self.game_files.gives_keyboard) && is_free {
                    clear.request_focus();
                }
                if clear.clicked() && !self.is_second_click(ui.ctx()) {
                    self.remember_click(ui.ctx());
                    self.game_files.asks = true;
                    self.game_files.gives_keyboard = clear.has_focus();
                }
            });
        });
    }

    fn ask_to_clear(&mut self, ui: &mut Ui, size: &str) {
        line_above(ui);
        ui.label(format!("Clear {size} of RuneScape’s files?"));
        ui.add_space(2.0);
        let about = "This can help when the game looks broken. RuneScape downloads them again while you play. Your characters, settings and screenshots stay.";
        ui.label(small(about).color(theme::now().weak_text));
        ui.add_space(8.0);
        let answer = ui.horizontal(|ui| {
            let text = format!("Clear {size}");
            let (clear, keep) = widgets::two_buttons(ui, &text, "Keep them");
            if std::mem::take(&mut self.game_files.gives_keyboard) {
                keep.request_focus();
            }
            let used = [&clear, &keep].into_iter().find(|b| b.has_focus());
            (
                clear.clicked(),
                keep.clicked(),
                used.map(|button| button.id),
            )
        });
        ui.add_space(8.0);
        let (clear, keep, used) = answer.inner;
        if !(clear || keep) || self.is_second_click(ui.ctx()) {
            return;
        }
        self.remember_click(ui.ctx());
        self.game_files.asks = false;
        self.game_files.gives_keyboard = used.is_some();
        if let Some(used) = used {
            // It would keep the keyboard for one frame more.
            ui.memory_mut(|memory| memory.surrender_focus(used));
        }
        if clear {
            self.game_files.is_clearing = true;
            self.loader.ask(Want::ClearGameFiles);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        let unit: u64 = if cfg!(windows) { 1024 } else { 1000 };
        let (mb, gb) = (unit.pow(2), unit.pow(3));
        for (bytes, text) in [
            (1, "1 MB"),
            (350 * mb, "350 MB"),
            (14 * gb + 200 * mb, "14.2 GB"),
            (gb, "1.0 GB"),
        ] {
            assert_eq!(size_text(bytes), text);
        }
    }
}
