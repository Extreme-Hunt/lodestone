//! The dialog for one account: sign in again, its RuneLite folder, remove.

use eframe::egui::{self, vec2};

use super::app::{Dialog, LodestoneApp, Task};
use super::settings::{dialog, entry, pane};
use super::widgets;
use crate::controller::Command;

impl LodestoneApp {
    pub(super) fn account_dialog(&mut self, ctx: &egui::Context, sub: String, removing: bool) {
        // It may just have been removed.
        let Some(account) = self.accounts.iter().find(|a| a.sub == sub).cloned() else {
            return;
        };
        let nickname = &account.nickname;
        let mut next = Some(Dialog::Account {
            sub: sub.clone(),
            removing,
        });
        let title = if removing {
            format!("Remove {nickname}?")
        } else {
            nickname.clone()
        };
        // Room for long folder names.
        let height = if removing { 220.0 } else { 330.0 };
        let take_keyboard = std::mem::take(&mut self.focus_dialog);
        let close = dialog(
            ctx,
            &title,
            vec2(560.0, height),
            take_keyboard,
            |ui, rect| {
                pane(ui, rect, "account", |ui| {
                    if removing {
                        ui.label(
                            "Lodestone signs this account out and forgets it. The account itself, \
                         its characters and its RuneLite folder stay as they are.",
                        );
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            let keep =
                                widgets::quiet_button(ui, "Keep", &format!("Keep {nickname}"));
                            if keep.clicked() {
                                self.focus_dialog = keep.has_focus();
                                next = Some(Dialog::Account {
                                    sub: sub.clone(),
                                    removing: false,
                                });
                            }
                            ui.add_enabled_ui(self.can_act(), |ui| {
                                let name = format!("Remove {nickname} from Lodestone");
                                if widgets::button(ui, "Remove", &name).clicked() {
                                    self.send(Task::Other, Command::Remove { sub: sub.clone() });
                                    next = None;
                                }
                            });
                        });
                        return;
                    }
                    let state = match (account.needs_sign_in, account.characters.len()) {
                        (true, _) => "Jagex asks you to sign in again before you can play.".into(),
                        (false, 0) => "Signed in. No characters yet.".into(),
                        (false, 1) => "Signed in, with 1 character.".into(),
                        (false, n) => format!("Signed in, with {n} characters."),
                    };
                    entry(ui, "Jagex account", &state, |ui| {
                        ui.add_enabled_ui(self.can_act(), |ui| {
                            let name = format!("Sign in to {nickname} again");
                            let again = if account.needs_sign_in {
                                widgets::button(ui, "Sign in again", &name)
                            } else {
                                widgets::quiet_button(ui, "Sign in again", &name)
                            };
                            if again.clicked() {
                                let sub = sub.clone();
                                self.send(Task::Other, Command::ReSignIn { sub });
                                next = None;
                            }
                        });
                    });
                    self.runelite_folder(ui, &account, "RuneLite settings folder");
                    let about = "Signs out and forgets this account on this computer";
                    entry(ui, "Remove from Lodestone", about, |ui| {
                        let name = format!("Remove {nickname}…");
                        let remove = widgets::quiet_button(ui, "Remove…", &name);
                        if remove.clicked() {
                            self.focus_dialog = remove.has_focus();
                            next = Some(Dialog::Account {
                                sub: sub.clone(),
                                removing: true,
                            });
                        }
                    });
                });
            },
        );
        if !close {
            self.dialog = next;
        }
    }
}
