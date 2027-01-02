//! Replacing Lodestone by the newer one, after a click on Update.

use std::fmt::Display;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui::accesskit::Live;
use eframe::egui::{self, Ui};

use super::app::{Dialog, LodestoneApp};
use super::{stray, theme, widgets};
use crate::feeds::update::{PAGE, Version};
use crate::log;
use crate::update::{Update, UpdateError};

/// An update that is on its way.
pub(super) struct Updating {
    pub version: Version,
    stage: Stage,
    /// The crashed games that the user saw before the click.
    seen: Vec<u64>,
}

enum Stage {
    /// With which part is there, as the bits of an `f32`.
    Fetching(Receiver<Result<Update, UpdateError>>, Arc<AtomicU32>),
    /// Until Lodestone is done with something else.
    Waiting(Update),
    Installing(Update, Receiver<Result<(), UpdateError>>),
    /// Lodestone closes as soon as it can.
    Installed(Update),
}

impl LodestoneApp {
    /// What the notice and About say about a newer version.
    pub(super) fn update_text(&self, version: Version) -> String {
        match self.updating.as_ref().map(|updating| &updating.stage) {
            None => format!("Lodestone {version} is available"),
            Some(Stage::Fetching(_, received)) => {
                let part = f32::from_bits(received.load(Ordering::Relaxed));
                let percent = (part.clamp(0.0, 1.0) * 100.0) as u32;
                format!("Downloading Lodestone {version}: {percent}%")
            }
            Some(Stage::Waiting(_)) => {
                format!("Waiting to install Lodestone {version}…")
            }
            Some(Stage::Installing(..) | Stage::Installed(_)) => {
                format!("Installing Lodestone {version}…")
            }
        }
    }

    /// Closing now could leave an update that isn't whole.
    pub(super) fn is_installing(&self) -> bool {
        let stage = self.updating.as_ref().map(|updating| &updating.stage);
        matches!(stage, Some(Stage::Installing(..)))
    }

    /// For when Lodestone ends at once. What is cut off is cleared away the
    /// next time.
    pub(super) fn finish_install(&self, longest: Duration) {
        if let Some(Stage::Installing(_, answer)) = self.updating.as_ref().map(|u| &u.stage) {
            let _ = answer.recv_timeout(longest);
        }
    }

    /// Whether Update is offered, or else Download.
    pub(super) fn can_update(&self) -> bool {
        self.updater.is_some() && !self.update_failed
    }

    /// The one button that fits what is happening, and before that a link.
    pub(super) fn update_buttons(&mut self, ui: &mut Ui, version: Version) {
        match self.updating.as_ref().map(|updating| &updating.stage) {
            Some(Stage::Fetching(..) | Stage::Waiting(_)) => {
                if widgets::quiet_button(ui, "Cancel", "Cancel the update").clicked() {
                    stray::after_click(ui.ctx());
                    self.updating = None;
                }
            }
            // Too late to stop.
            Some(Stage::Installing(..) | Stage::Installed(_)) => {
                ui.add(egui::Spinner::new().size(20.0).color(theme::now().gold));
            }
            None if self.can_update() => {
                let name = "Update Lodestone and open it again";
                if widgets::quiet_button(ui, "Update", name).clicked() {
                    stray::after_click(ui.ctx());
                    self.start_update(ui.ctx(), version);
                }
                ui.add_space(4.0);
                if widgets::link(ui, "What’s new", "What is new in this version").clicked() {
                    self.browse(ui.ctx(), PAGE);
                }
            }
            None => {
                let name = "Download the new Lodestone";
                if widgets::quiet_button(ui, "Download", name).clicked() {
                    self.browse(ui.ctx(), PAGE);
                }
            }
        }
    }

    fn start_update(&mut self, ctx: &egui::Context, version: Version) {
        let Some(updater) = self.updater.clone() else {
            return;
        };
        let (sender, answer) = channel();
        let received = Arc::new(AtomicU32::new(0));
        let (progress, ctx) = (received.clone(), ctx.clone());
        // Cancelled, it finishes and nobody listens.
        std::thread::spawn(move || {
            let fetched = updater.fetch(version, &|part| {
                progress.store(part.to_bits(), Ordering::Relaxed);
                ctx.request_repaint();
            });
            let _ = sender.send(fetched);
            drop(sender);
            ctx.request_repaint();
        });
        let stage = Stage::Fetching(answer, received);
        let seen = self.crashes.iter().map(|crash| crash.game.id).collect();
        self.updating = Some(Updating {
            version,
            stage,
            seen,
        });
        // What comes from now on has to be read first.
        self.message = None;
    }

    /// Goes on when the step before is done. Also while the window is hidden.
    pub(super) fn continue_update(&mut self, ctx: &egui::Context) {
        let Some(Updating {
            version,
            stage,
            seen,
        }) = self.updating.take()
        else {
            return;
        };
        let has_news = self.has_error() || self.crashes.iter().any(|c| !seen.contains(&c.game.id));
        let is_idle = self.is_idle(ctx) && !has_news;
        let next = match stage {
            Stage::Fetching(answer, received) => match answer.try_recv() {
                Ok(fetched) => fetched.map(Stage::Waiting),
                Err(TryRecvError::Empty) => Ok(Stage::Fetching(answer, received)),
                Err(TryRecvError::Disconnected) => Err(stopped()),
            },
            Stage::Waiting(update) if is_idle => Ok(self.install(ctx, update)),
            Stage::Installing(update, answer) => match answer.try_recv() {
                Ok(installed) => installed.map(|()| Stage::Installed(update)),
                Err(TryRecvError::Empty) => Ok(Stage::Installing(update, answer)),
                Err(TryRecvError::Disconnected) => Err(stopped()),
            },
            Stage::Installed(update) if is_idle && !self.quitting => {
                self.reopen.replace(Some(update.clone()));
                self.quit(ctx);
                Ok(Stage::Installed(update))
            }
            stage => Ok(stage),
        };
        match next {
            Ok(stage) => {
                if is_idle && matches!(stage, Stage::Waiting(_) | Stage::Installed(_)) {
                    ctx.request_repaint();
                }
                self.updating = Some(Updating {
                    version,
                    stage,
                    seen,
                });
            }
            // That one can be tried again.
            Err(UpdateError::Download(cause)) => {
                log::note("downloading an update", &cause);
                let why = UpdateError::Download(cause);
                self.add_error(&format!("Couldn’t update Lodestone: {why}"));
            }
            Err(why) => {
                // With what its text leaves out.
                log::note("updating Lodestone", &format_args!("{why:?}"));
                self.stop_updating(&why);
            }
        }
    }

    /// From now on it only offers the download.
    pub(super) fn stop_updating(&mut self, why: &dyn Display) {
        self.update_failed = true;
        self.add_error(&format!(
            "Couldn’t update Lodestone: {why}. You can still download it and install it yourself."
        ));
    }

    fn install(&self, ctx: &egui::Context, update: Update) -> Stage {
        let (sender, answer) = channel();
        if let Some(updater) = self.updater.clone() {
            let (update, ctx) = (update.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = sender.send(updater.install(&update));
                drop(sender);
                ctx.request_repaint();
            });
        }
        Stage::Installing(update, answer)
    }

    /// Whether closing now interrupts nothing.
    fn is_idle(&self, ctx: &egui::Context) -> bool {
        // What was chosen in there isn't saved yet.
        let is_choosing = matches!(self.dialog, Some(Dialog::Group))
            || self.is_picking()
            || self.copying_wall
            || self.wall_wanted.is_some();
        let is_writing = !self.drafts.is_empty() && ctx.text_edit_focused();
        let is_busy = self.outside.making.is_some() || self.game_files.is_clearing;
        let is_working = self.task.is_some()
            || !self.starts.is_empty()
            || self.queued > 0
            || self.ready.is_busy();
        !is_choosing && !is_writing && !is_busy && (self.worker_gone || !is_working)
    }

    /// For a label with `update_text`. A screen reader doesn't have to say
    /// every percent.
    pub(super) fn announce_update(&self, label: &egui::Response) {
        let stage = self.updating.as_ref().map(|updating| &updating.stage);
        if !matches!(stage, Some(Stage::Fetching(..))) {
            widgets::announce(label, Live::Polite);
        }
    }
}

fn stopped() -> UpdateError {
    UpdateError::Install("something stopped working".into())
}
