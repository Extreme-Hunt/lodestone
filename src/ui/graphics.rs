//! Settings, Graphics: the cards of this computer, which one games use, and
//! whether something is wrong with them.

use eframe::egui::accesskit::{Live, Role};
use eframe::egui::{self, Sense, Ui, WidgetInfo, vec2};

use super::app::LodestoneApp;
use super::settings::{heading, line_above, small};
use super::status::{Light, paint};
use super::{theme, widgets};
use crate::feeds::loader::{Got, Want};
use crate::graphics::{Driver, Found, Kind, is_no_card, short_name};
use crate::platform;

/// Long enough to see that something happened.
const CHECK_SECONDS: f64 = 1.0;
/// A graphics driver can hang. After this long the page goes on without it.
const PATIENCE: f64 = 10.0;
const COPIED_SECONDS: f64 = 2.0;

/// What the page knows.
#[derive(Default)]
pub(super) struct Checked {
    found: Option<Found>,
    /// On which card RuneLite ran the last time.
    runelite: Option<String>,
    /// Something may have changed since.
    pub is_old: bool,
    clicked_at: Option<f64>,
    /// The question that isn't answered yet.
    asked_at: Option<f64>,
    /// And won't be soon.
    has_no_answer: bool,
    copied_at: Option<f64>,
}

impl Checked {
    pub fn take(&mut self, got: Option<Got>) {
        self.asked_at = None;
        self.has_no_answer = false;
        (self.found, self.runelite) = match got {
            Some(Got::Graphics { found, runelite }) => (Some(found), runelite),
            _ => (Some(Found::default()), None),
        };
    }
}

#[derive(Debug, PartialEq)]
struct Line {
    light: Light,
    title: String,
    detail: String,
    /// What the user can do about it, in a terminal.
    command: Option<String>,
}

fn line(light: Light, title: impl Into<String>, detail: impl Into<String>) -> Line {
    Line {
        light,
        title: title.into(),
        detail: detail.into(),
        command: None,
    }
}

const GOOD: Light = Light::Online(None);
const BAD: Light = Light::Announced;

fn check(found: &Found, runelite: Option<&str>, chosen: Option<Kind>) -> Vec<Line> {
    let names: Vec<_> = found.cards.iter().map(|c| c.name.as_str()).collect();
    let mut lines = vec![match names.as_slice() {
        [] => line(
            Light::Unknown,
            "Lodestone can’t see which graphics card you have",
            "Games may still find it",
        ),
        [name] => line(GOOD, "One graphics card found", *name),
        [all @ .., last] => {
            let count = match all.len() {
                1 => "Two".to_owned(),
                others => (others + 1).to_string(),
            };
            let detail = format!("{} and {last}", all.join(", "));
            line(GOOD, format!("{count} graphics cards found"), detail)
        }
    }];
    match &found.driver {
        None => {}
        Some(Driver::Fits { version }) => lines.push(line(
            GOOD,
            "The NVIDIA driver for Flatpak fits",
            format!("Version {version}, the same as your system"),
        )),
        Some(Driver::Missing { command }) => lines.push(Line {
            command: Some(command.clone()),
            ..line(
                BAD,
                "The NVIDIA driver for Flatpak is missing",
                "Without it, games run without that card and can be very slow. Run the command in a terminal, and open Lodestone again.",
            )
        }),
    }
    if let Some(name) = runelite {
        lines.push(last_time(found, name, chosen));
    }
    lines
}

fn last_time(found: &Found, name: &str, chosen: Option<Kind>) -> Line {
    let last = "The last time it started";
    if is_no_card(name) {
        let title = "RuneLite ran without your graphics card";
        return line(BAD, title, format!("{last}. That is very slow."));
    }
    let name = short_name(name);
    let title = format!("RuneLite used {name}");
    let is_slow = found.card(Kind::Economical).is_some_and(|c| c.name == name);
    match found.card(Kind::Fast) {
        Some(fast) if is_slow && found.can_choose && chosen.is_none() => {
            let advice = format!("{last}. Choose {} below to make it faster.", fast.name);
            line(BAD, title, advice)
        }
        _ => line(GOOD, title, last),
    }
}

impl LodestoneApp {
    pub(super) fn graphics_page(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        if std::mem::take(&mut self.graphics.is_old) {
            self.ask_graphics(now);
        }
        let found = self.graphics_found(ui, now);

        egui::Sides::new().height(widgets::ROW).shrink_left().show(
            ui,
            |ui| heading(ui, "Graphics check"),
            |ui| {
                // Not disabled meanwhile: that would take the keyboard away.
                let again = widgets::quiet_button(ui, "Check again", "Check graphics again");
                if again.clicked() && found.is_some() {
                    self.graphics.clicked_at = Some(now);
                    self.ask_graphics(now);
                }
            },
        );
        ui.add_space(6.0);
        let Some(found) = found else {
            ui.horizontal(|ui| {
                ui.set_min_height(44.0);
                widgets::announce(&ui.label("Checking…"), Live::Polite);
                ui.add(egui::Spinner::new().size(16.0).color(theme::now().gold));
            });
            return;
        };
        let runelite = self.graphics.runelite.as_deref();
        let mut lines = check(&found, runelite, self.prefs.graphics_card);
        if self.graphics.has_no_answer {
            let no_answer = line(
                BAD,
                "Your graphics driver doesn’t answer",
                "What you see here can be old. Restarting your computer may help.",
            );
            if found.cards.is_empty() {
                lines.remove(0);
            }
            lines.insert(0, no_answer);
        }
        for line in lines {
            self.graphics_line(ui, &line, now);
        }
        let before = self.prefs.clone();
        self.card_choice(ui, &found);
        if found.needs_fix {
            ui.add_space(14.0);
            heading(ui, "RuneScape");
            let text = "Use the fix for NVIDIA on Wayland";
            if widgets::checkbox(ui, before.nvidia_fix, text).clicked() {
                self.prefs.nvidia_fix ^= true;
            }
            ui.label(small(
                "For when RuneScape is very slow or doesn’t find your graphics card. It’s Jagex’s own workaround, and doesn’t work on every computer. If RuneScape no longer starts, switch it off.",
            ));
            if before.nvidia_fix && before.graphics_card.is_some() {
                ui.label(small("RuneScape doesn’t use the graphics card that you chose above while this is on."));
            }
        }
        if self.prefs != before {
            self.save_preferences();
        }
    }

    fn ask_graphics(&mut self, now: f64) {
        self.graphics.asked_at = Some(now);
        self.loader.ask(Want::Graphics);
    }

    /// What is known, or nothing while it still checks.
    fn graphics_found(&mut self, ui: &Ui, now: f64) -> Option<Found> {
        let Checked {
            found,
            clicked_at,
            asked_at,
            ..
        } = &self.graphics;
        let left = clicked_at.map_or(0.0, |at| at + CHECK_SECONDS - now);
        if left > 0.0 {
            ui.request_repaint_after_secs(left as f32);
            return None;
        }
        let Some(asked_at) = *asked_at else {
            return found.clone();
        };
        if now - asked_at > PATIENCE {
            if !self.graphics.has_no_answer {
                let why = "the graphics driver doesn't answer";
                crate::log::note("looking for graphics cards", &why);
                self.graphics.has_no_answer = true;
            }
            // Games don't need this answer, so a choice may work all the same.
            return Some(self.graphics.found.clone().unwrap_or(Found {
                can_choose: self.prefs.graphics_card.is_some(),
                ..Found::default()
            }));
        }
        // After a click, what was known may not be so any more.
        found.clone().filter(|_| *clicked_at != Some(asked_at))
    }

    fn card_choice(&mut self, ui: &mut Ui, found: &Found) {
        let is_chosen = self.prefs.graphics_card.is_some();
        let has_both = [Kind::Fast, Kind::Economical].map(|kind| found.card(kind).is_some());
        if !found.can_choose && !is_chosen && has_both != [true, true] {
            return;
        }
        ui.add_space(14.0);
        heading(ui, "Graphics card for games");
        ui.add_space(4.0);
        if !found.can_choose {
            if has_both == [true, true] {
                // Only on Linux. Windows can always do it.
                ui.label(small(
                    "To choose one here, your system needs “switcheroo-control”. It isn’t installed, or it doesn’t answer.",
                ));
            }
            if is_chosen {
                ui.label(small("The one that you chose can’t be used now."));
            }
        }
        let name = |kind, otherwise: &str| {
            let card = found.card(kind);
            card.map_or(otherwise.to_owned(), |card| card.name.clone())
        };
        let all = [
            (
                None,
                "Let the system choose".to_owned(),
                "As it goes without Lodestone",
            ),
            (
                Some(Kind::Fast),
                name(Kind::Fast, "The fast graphics card"),
                "Faster. Uses more battery",
            ),
            (
                Some(Kind::Economical),
                name(Kind::Economical, "The economical graphics card"),
                "Saves battery. Slower",
            ),
        ];
        let possible = match (found.can_choose, is_chosen) {
            (true, _) => &all[..],
            (false, true) => &all[..1],
            (false, false) => return,
        };
        for &(kind, ref name, detail) in possible {
            let is_chosen = self.prefs.graphics_card == kind;
            if widgets::radio(ui, is_chosen, name, detail).clicked() {
                self.prefs.graphics_card = kind;
            }
        }
        ui.label(small(platform::GRAPHICS_HINT));
    }

    fn graphics_line(&mut self, ui: &mut Ui, line: &Line, now: f64) {
        line_above(ui);
        egui::Sides::new().height(44.0).shrink_left().show(
            ui,
            |ui| {
                ui.horizontal_top(|ui| {
                    let (place, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                    paint(ui, place.center(), line.light);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let title = ui.add(egui::Label::new(&line.title).wrap());
                        if line.light == BAD {
                            let text = format!("Warning: {}", line.title);
                            title.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
                        }
                        ui.add(egui::Label::new(small(&line.detail)).wrap());
                        if let Some(command) = &line.command {
                            let command = small(command).color(theme::now().text);
                            ui.add(egui::Label::new(command).wrap());
                        }
                    });
                });
            },
            |ui| {
                let Some(command) = &line.command else { return };
                let copied = self.graphics.copied_at;
                let is_copied = copied.is_some_and(|at| now - at < COPIED_SECONDS);
                let text = if is_copied { "Copied" } else { "Copy command" };
                if widgets::quiet_button(ui, text, text).clicked() {
                    ui.copy_text(command.clone());
                    self.graphics.copied_at = Some(now);
                    ui.request_repaint_after_secs(COPIED_SECONDS as f32);
                }
            },
        );
        ui.add_space(8.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::Card;

    fn laptop() -> Found {
        let card = |name: &str, kind| Card {
            name: name.into(),
            kind,
        };
        Found {
            cards: vec![
                card("NVIDIA GeForce RTX 4060", Kind::Fast),
                card("Intel UHD Graphics 630", Kind::Economical),
            ],
            can_choose: true,
            ..Found::default()
        }
    }

    #[test]
    fn the_cards_are_counted_and_named() {
        let mut found = laptop();
        let first = |found: &Found| {
            let line = check(found, None, None).remove(0);
            (line.title, line.detail)
        };
        let text = |title: &str, detail: &str| (title.to_owned(), detail.to_owned());
        let both = "NVIDIA GeForce RTX 4060 and Intel UHD Graphics 630";
        assert_eq!(first(&found), text("Two graphics cards found", both));
        found.cards.truncate(1);
        let one = text("One graphics card found", "NVIDIA GeForce RTX 4060");
        assert_eq!(first(&found), one);
        found.cards.clear();
        assert!(first(&found).0.contains("can’t see"));
        assert_eq!(check(&found, None, None)[0].light, Light::Unknown);
    }

    #[test]
    fn advice_only_comes_when_it_helps() {
        let last = |found: &Found, name: &str, chosen| check(found, Some(name), chosen).remove(1);
        let slow = "Intel(R) UHD Graphics 630";
        let advice = last(&laptop(), slow, None);
        assert_eq!(advice.light, BAD);
        assert!(advice.detail.contains("Choose NVIDIA GeForce RTX 4060"));
        for chosen in [Kind::Economical, Kind::Fast] {
            assert_eq!(last(&laptop(), slow, Some(chosen)).light, GOOD);
        }
        let fast = last(&laptop(), "NVIDIA GeForce RTX 4060/PCIe/SSE2", None);
        assert_eq!(fast.light, GOOD);
        let mut fixed = laptop();
        fixed.can_choose = false;
        assert_eq!(last(&fixed, slow, None).light, GOOD);
        assert_eq!(last(&fixed, "llvmpipe (LLVM 21)", None).light, BAD);
    }
}
