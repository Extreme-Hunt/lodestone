//! Starting a game without the window: the menu of Lodestone's icon, and
//! shortcuts. The settings make those.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{self, Rect, Ui, UiBuilder, vec2};

use super::app::{LodestoneApp, STOPPED};
use super::settings::small;
use super::widgets;
use crate::auth::api::Character;
use crate::clients::Client;
use crate::clients::rs3::World;
use crate::platform;
use crate::preferences::Start;
use crate::shortcut::{Wish, title};
use crate::tray::Offer;

/// Makes one with this name, or one like it that is free. Returns that.
pub type MakeShortcut = dyn Fn(&str, &Wish) -> std::io::Result<String> + Send + Sync;

#[derive(Default)]
pub(super) struct Outside {
    /// What was asked and not started yet.
    pub wishes: VecDeque<Vec<Wish>>,
    /// What was asked and hasn't started yet, or is just starting.
    pub started: Vec<Start>,
    /// Something went wrong that nobody would see now.
    pub must_show: bool,
    /// What the menu has.
    offered: Vec<Offer>,
    make: Option<Arc<MakeShortcut>>,
    /// The system may ask the user something first.
    pub making: Option<Receiver<std::io::Result<String>>>,
    /// Lodestone is just starting, so nobody has to know.
    pub may_wait: bool,
    /// The character whose clients are shown in the settings.
    open: Option<String>,
    /// What its new shortcut is called.
    made: Option<String>,
}

impl Outside {
    pub fn new(wish: Option<Wish>, make: Option<Arc<MakeShortcut>>) -> Self {
        Self {
            wishes: wish.map(|wish| vec![wish]).into_iter().collect(),
            make,
            may_wait: true,
            ..Self::default()
        }
    }

    /// With the settings.
    pub fn close(&mut self) {
        self.open = None;
        self.made = None;
    }
}

const LINK: &str = "Shortcut";

impl LodestoneApp {
    /// Keeps the menu as the window is.
    pub(super) fn offer(&mut self) {
        let all = self.offers();
        if all != self.outside.offered
            && let Some(tray) = &mut self.tray
        {
            tray.offer(all.clone());
            self.outside.offered = all;
        }
    }

    fn offers(&self) -> Vec<Offer> {
        let can_play = |start: &Start| {
            let mut all = self.accounts.iter().filter(|a| a.sub == start.sub);
            let has_it = |c: &Character| c.account_id == start.character_id;
            all.any(|a| !a.needs_sign_in && a.characters.iter().any(has_it))
        };
        let groups = self.prefs.groups.iter().filter_map(|group| {
            let starts = self.in_order(&group.starts);
            let can_start = starts.iter().filter(|s| s.client.exists() && can_play(s));
            let wishes: Vec<_> = can_start
                .filter_map(|s| Wish::new(s.client, &s.character_id))
                .collect();
            let text = match wishes.len() {
                0 => return None,
                1 => format!("{} (1 character)", group.name),
                count => format!("{} ({count} characters)", group.name),
            };
            Some(Offer::Group { text, wishes })
        });
        let clients = self.prefs.simple_clients();
        let accounts = self.shown_accounts().into_iter();
        let accounts = accounts.filter(|account| !account.needs_sign_in);
        let characters = accounts.flat_map(|account| account.characters);
        let characters = characters.filter_map(|character| {
            let id = &character.account_id;
            let wishes: Vec<_> = clients.iter().filter_map(|c| Wish::new(*c, id)).collect();
            (!wishes.is_empty()).then(|| Offer::Character {
                name: character.name().to_owned(),
                wishes,
            })
        });
        groups.chain(characters).collect()
    }

    /// Waits until the accounts are known, and for anything else that is going
    /// on.
    pub(super) fn fulfil_wishes(&mut self, ctx: &egui::Context) {
        if self.outside.wishes.is_empty() {
            return;
        }
        if self.worker_gone {
            self.outside.wishes.clear();
            self.add_error(STOPPED);
            return self.open_again(ctx);
        }
        if !self.can_start() {
            // Such as for a sign-in, which can take minutes.
            if !self.outside.may_wait {
                self.outside.may_wait = true;
                self.say_outside("Your game starts when Lodestone is done with this");
                self.open_again(ctx);
            }
            return;
        }
        if !self.has_accounts_list {
            self.outside.wishes.clear();
            self.add_error("Your game didn’t start: Lodestone couldn’t read its accounts");
            return self.open_again(ctx);
        }
        let mut problems = vec![];
        while let Some(wishes) = self.outside.wishes.pop_front() {
            problems.extend(self.fulfil(ctx, &wishes));
        }
        for problem in &problems {
            self.add_error(problem);
        }
        if !problems.is_empty() {
            self.open_again(ctx);
        }
    }

    /// An error stays: maybe nobody has read it yet.
    fn say_outside(&mut self, text: &str) {
        if !self.has_error() {
            self.say(text);
        }
    }

    /// Returns what the user has to know.
    fn fulfil(&mut self, ctx: &egui::Context, wishes: &[Wish]) -> Option<String> {
        let mut starts = vec![];
        let mut problem = None;
        for wish in wishes {
            let has_it = |c: &Character| c.account_id == wish.character_id();
            let mut accounts = self.accounts.iter();
            let account = accounts.find(|account| account.characters.iter().any(has_it));
            let client = wish.client();
            let Some(account) = account.filter(|_| client.exists()) else {
                let why = "Lodestone doesn’t have that character or client any more. Was it a shortcut? Remove it, and make a new one in Settings, Characters.";
                problem = Some(why.to_owned());
                continue;
            };
            let mut games = self.running.iter();
            let game = games.find(|game| {
                let is_it = game.character_id == wish.character_id();
                is_it && game.client == client.name() && !game.stopping
            });
            match game {
                // Who asks for a game that runs wants to see it.
                Some(game) if wishes.len() == 1 => {
                    let is_shown = game.front.as_ref().is_some_and(|front| front.show());
                    if !is_shown {
                        self.open_again(ctx);
                    }
                    return None;
                }
                Some(_) => {}
                None if account.needs_sign_in => {
                    problem = Some(format!("{} has to sign in again", account.nickname));
                }
                None => starts.push(Start {
                    client,
                    sub: account.sub.clone(),
                    character_id: wish.character_id().to_owned(),
                    world: World::Live,
                }),
            }
        }
        if !starts.is_empty() {
            // An error stays: maybe nobody has read it yet.
            self.message.take_if(|message| !message.is_error);
            self.outside.started.extend(starts.iter().cloned());
            self.queue(starts);
        } else if problem.is_none() {
            self.say_outside("Everyone in that group is playing already");
            self.open_again(ctx);
        }
        problem
    }

    /// For a game that was asked for somewhere else: the window may be anywhere.
    pub(super) fn show_if_from_outside(&mut self) {
        let now = self.starts.front();
        let mut started = self.outside.started.iter();
        let is_now = |start: &Start| now.is_some_and(|now| now.is_same_game(start));
        self.outside.must_show |= started.any(is_now);
    }

    fn make_shortcut(&mut self, ctx: &egui::Context, name: &str, wish: Wish) {
        let Some(make) = self.outside.make.clone() else {
            return;
        };
        let (sender, made) = channel();
        let (ctx, title) = (ctx.clone(), title(name, wish.client()));
        std::thread::spawn(move || {
            let _ = sender.send(make(&title, &wish));
            ctx.request_repaint();
        });
        self.outside.made = None;
        self.outside.making = Some(made);
    }

    pub(super) fn take_made(&mut self) {
        let made = match self.outside.making.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) | None => return,
            Some(made) => made,
        };
        self.outside.making = None;
        let Ok(made) = made else { return };
        match made {
            Ok(name) => self.outside.made = Some(name),
            Err(e) => {
                crate::log::note("making a shortcut", &e);
                self.error(format!("Couldn’t make the shortcut: {e}"));
            }
        }
    }

    /// What the link in the line of a character takes, with space before it.
    pub(super) fn shortcut_width(&self, ui: &Ui) -> f32 {
        if self.outside.make.is_none() {
            return 0.0;
        }
        let font = super::theme::regular(16.0);
        let color = super::theme::now().link;
        let text = ui.painter().layout_no_wrap(LINK.into(), font, color);
        text.size().x + 24.0
    }

    /// The link at the right of `line`, and below it what it opens.
    pub(super) fn shortcut(&mut self, ui: &mut Ui, line: Rect, character: &Character) {
        if self.outside.make.is_none() {
            return;
        }
        let id = &character.account_id;
        let size = vec2(self.shortcut_width(ui) - 8.0, widgets::ROW);
        let place = egui::Align2::RIGHT_CENTER.align_size_within_rect(size, line);
        let is_open = self.outside.open.as_ref() == Some(id);
        let name = character.name();
        let spoken = match is_open {
            true => format!("Close shortcut for {name}"),
            false => format!("Shortcut for {name}"),
        };
        let link = ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
            widgets::link(ui, LINK, &spoken)
        });
        if link.inner.clicked() {
            self.outside.open = (!is_open).then(|| id.clone());
            self.outside.made = None;
            return;
        }
        if !is_open {
            return;
        }
        let mut wanted = None;
        ui.indent(("shortcut", id), |ui| {
            ui.label(small(platform::SHORTCUT));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for client in Client::ALL.into_iter().filter(|client| client.exists()) {
                    let text = client.name();
                    let spoken = format!("Make a shortcut: {text} as {name}");
                    widgets::only_when(ui, self.outside.making.is_none(), |ui| {
                        if widgets::quiet_button(ui, text, &spoken).clicked() {
                            wanted = Wish::new(client, id);
                        }
                    });
                }
            });
            ui.add_space(2.0);
            let text = match &self.outside.made {
                Some(made) => format!("{}: {made}", platform::SHORTCUT_MADE),
                None => {
                    "A shortcut only says which character to start. It doesn’t hold your login."
                        .into()
                }
            };
            let told = ui.label(small(&text));
            widgets::announce(&told, egui::accesskit::Live::Polite);
            ui.add_space(8.0);
        });
        if let Some(wish) = wanted {
            self.make_shortcut(ui.ctx(), name, wish);
        }
    }
}
