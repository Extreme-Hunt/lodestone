//! Starting a game without the window: the menu of Lodestone's icon, and
//! shortcuts. The settings make those.

use std::collections::VecDeque;

use eframe::egui::{self, Rect, Ui, UiBuilder, vec2};

use super::app::LodestoneApp;
use super::settings::small;
use super::widgets;
use crate::auth::api::Character;
use crate::clients::Client;
use crate::platform;
use crate::preferences::Start;
use crate::shortcut::{Wish, title};
use crate::tray::Offer;

/// Makes one with this name.
pub type MakeShortcut = dyn Fn(&str, &Wish) -> std::io::Result<()>;

#[derive(Default)]
pub(super) struct Outside {
    /// What was asked and not started yet.
    pub wishes: VecDeque<Vec<Wish>>,
    /// What the menu has.
    offered: Vec<Offer>,
    make: Option<Box<MakeShortcut>>,
    /// The character whose clients are shown in the settings.
    open: Option<String>,
    /// For which client that one got a shortcut.
    made: Option<Client>,
}

impl Outside {
    pub fn new(wish: Option<Wish>, make: Option<Box<MakeShortcut>>) -> Self {
        Self {
            wishes: wish.map(|wish| vec![wish]).into_iter().collect(),
            make,
            ..Self::default()
        }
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
        let can_play = |sub: &str| {
            let mut all = self.accounts.iter();
            all.any(|a| a.sub == sub && !a.needs_sign_in)
        };
        let groups = self.prefs.groups.iter().filter_map(|group| {
            let starts = self.in_order(&group.starts);
            let can_start = starts
                .iter()
                .filter(|s| s.client.exists() && can_play(&s.sub));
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
        while self.can_start()
            && let Some(wishes) = self.outside.wishes.pop_front()
        {
            self.fulfil(ctx, &wishes);
        }
    }

    fn fulfil(&mut self, ctx: &egui::Context, wishes: &[Wish]) {
        let mut starts = vec![];
        let mut problem = None;
        for wish in wishes {
            let has_it = |c: &Character| c.account_id == wish.character_id();
            let mut accounts = self.accounts.iter();
            let account = accounts.find(|account| account.characters.iter().any(has_it));
            let client = wish.client();
            let Some(account) = account.filter(|_| client.exists()) else {
                let why = "This shortcut is for a character or a client that Lodestone doesn’t have any more — remove it, and make a new one in Settings, Characters";
                problem = Some(why.to_owned());
                continue;
            };
            let mut games = self.running.iter();
            let game = games.find(|game| {
                game.character_id == wish.character_id() && game.client == client.name()
            });
            match game {
                // Who asks for a game that runs wants to see it.
                Some(game) if wishes.len() == 1 => {
                    let is_shown = game.front.as_ref().is_some_and(|front| front.show());
                    if !is_shown {
                        self.open_again(ctx);
                    }
                    return;
                }
                Some(_) => {}
                None if account.needs_sign_in => {
                    problem = Some(format!("{} has to sign in again", account.nickname));
                }
                None => starts.push(Start {
                    client,
                    sub: account.sub.clone(),
                    character_id: wish.character_id().to_owned(),
                }),
            }
        }
        self.start_all(starts);
        if let Some(problem) = problem {
            self.error(problem);
            self.open_again(ctx);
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
        let Some(make) = &self.outside.make else {
            return;
        };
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
        let mut failed = None;
        ui.indent(("shortcut", id), |ui| {
            ui.label(small(platform::SHORTCUT));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for client in Client::ALL.into_iter().filter(|client| client.exists()) {
                    let text = client.name();
                    let spoken = format!("Make a shortcut: {text} as {name}");
                    if widgets::quiet_button(ui, text, &spoken).clicked()
                        && let Some(wish) = Wish::new(client, id)
                    {
                        match make(&title(name, client), &wish) {
                            Ok(()) => self.outside.made = Some(client),
                            Err(e) => failed = Some(e),
                        }
                    }
                }
            });
            ui.add_space(2.0);
            let text = match self.outside.made {
                Some(client) => format!("{}: {}", platform::SHORTCUT_MADE, title(name, client)),
                None => {
                    "A shortcut only says which character to start. It doesn’t hold your login."
                        .into()
                }
            };
            let told = ui.label(small(&text));
            widgets::announce(&told, egui::accesskit::Live::Polite);
            ui.add_space(8.0);
        });
        if let Some(e) = failed {
            self.outside.made = None;
            self.error(format!("Couldn’t make the shortcut: {e}"));
        }
    }
}
