//! Quick launch, in the code the simple view: every character with its own
//! buttons, for starting several games one after another. No tabs, no news.

use eframe::egui::accesskit::Role;
use eframe::egui::{
    self, Align, Color32, CursorIcon, Margin, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo, vec2,
};

use super::app::{Dialog, LodestoneApp, RunningGame, Start, StartState, Task};
use super::play_panel::ALL_HIDDEN;
use super::running::{self, show_name, stop_text};
use super::settings::Page;
use super::surface::{self, Kind};
use super::{theme, widgets};
use crate::auth::api::Character;
use crate::clients::Client;
use crate::controller::Command;
use crate::feeds::Game;
use crate::settings::AccountEntry;

const WIDTH: f32 = 640.0;
const ROW: f32 = 54.0;
/// Fits "Starting…", so nothing moves when the text changes.
const BUTTON: Vec2 = vec2(120.0, 40.0);
/// The names of the clients just fit.
const SMALLEST_BUTTON: f32 = 88.0;
const GAP: f32 = 10.0;
/// Between a name and the first button.
const BEFORE_BUTTONS: f32 = 12.0;
/// With this much, "RuneScape running" and Stop fit below a name.
const SMALLEST_NAME: f32 = 124.0 + STOP;
/// For Stop, with the space before it.
const STOP: f32 = 40.0;
const NAME_SIZE: f32 = 18.0;

impl LodestoneApp {
    pub(super) fn simple_view(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .auto_shrink(false)
            .content_margin(Margin::symmetric(20, 28))
            .show(ui, |ui| {
                let all = ui.available_rect_before_wrap();
                let side = ((all.width() - WIDTH) / 2.0).max(0.0);
                let column = all.shrink2(vec2(side, 0.0));
                ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let clients = self.prefs.simple_clients();
                    let mut games = vec![Game::OldSchool, Game::RuneScape];
                    games.retain(|game| clients.iter().any(|client| client.game() == *game));
                    if !games.is_empty() {
                        plate(ui, |ui| {
                            let size = vec2(ui.available_width(), 30.0);
                            let (line, _) = ui.allocate_exact_size(size, Sense::hover());
                            for (game, align) in games.into_iter().zip([Align::Min, Align::Max]) {
                                self.status(ui, game, line, align, true);
                            }
                        });
                    }
                    if self.accounts.is_empty() {
                        self.no_accounts(ui);
                    }
                    if self.is_all_hidden() {
                        self.all_hidden(ui);
                    }
                    for account in self.shown_accounts() {
                        plate(ui, |ui| self.account_rows(ui, &account));
                    }
                    if self.prefs.show_dragonwilds {
                        plate(ui, |ui| self.dragonwilds_row(ui));
                    }
                });
            });
    }

    fn no_accounts(&mut self, ui: &mut Ui) {
        plate(ui, |ui| {
            row(ui, "Your characters appear here", theme::now().text, |ui| {
                widgets::only_when(ui, self.can_act(), |ui| {
                    let text = "Sign in to Jagex";
                    if widgets::button(ui, text, text).clicked() {
                        self.send(Task::Other, Command::AddAccount);
                    }
                });
            });
        });
    }

    fn all_hidden(&mut self, ui: &mut Ui) {
        plate(ui, |ui| {
            row(ui, ALL_HIDDEN, theme::now().text, |ui| {
                let text = "Choose characters";
                let choose = widgets::button(ui, text, text);
                if choose.clicked() {
                    self.open_dialog(Dialog::Settings(Page::Characters), &choose, choose.id);
                }
            });
        });
    }

    fn account_rows(&mut self, ui: &mut Ui, account: &AccountEntry) {
        heading(ui, &account.nickname);
        if account.needs_sign_in {
            let name = format!("Sign in to {} again", account.nickname);
            row(ui, "Sign-in needed", theme::now().warn, |ui| {
                widgets::only_when(ui, self.can_act(), |ui| {
                    if widgets::button(ui, "Sign in again", &name).clicked() {
                        let sub = account.sub.clone();
                        self.send(Task::Other, Command::ReSignIn { sub });
                    }
                });
            });
            return;
        }
        if account.characters.is_empty() {
            row(ui, "No characters yet", theme::now().text, |_| {});
        }
        let button = self.button_size(ui);
        for character in &account.characters {
            let name = character.name();
            if self.asks_to_stop(character) {
                self.stop_row(ui);
                continue;
            }
            // The last started one when a client runs twice.
            let running: Vec<_> = Client::ALL
                .iter()
                .filter_map(|client| {
                    let mut games = self.running.iter().rev();
                    games.find(|g| {
                        g.character_id == character.account_id && g.client == client.name()
                    })
                })
                .map(|game| (game.client, game.front.clone()))
                .collect();
            let games = self.running.iter();
            let games = games.filter(|g| g.character_id == character.account_id);
            let (ending, stoppable): (Vec<_>, Vec<_>) = games.partition(|g| g.stopping);
            let stoppable: Vec<_> = stoppable.into_iter().map(|g| g.id).collect();
            let count = running_games(&self.running, character);
            let names: Vec<_> = running.iter().map(|(client, _)| *client).collect();
            let names = names.join(", ");
            // The first that fits.
            let details = match stoppable.is_empty() {
                true => vec![
                    format!("Stopping {names}…"),
                    format!("Stopping {count} games…"),
                ],
                false => vec![
                    format!("{names} running"),
                    names.clone(),
                    format!("{count} games running"),
                ],
            };
            let is_stopping = !ending.is_empty() && stoppable.is_empty();
            let room = if stoppable.is_empty() { 0.0 } else { STOP };
            let color = if stoppable.is_empty() {
                theme::now().weak_text
            } else {
                theme::now().good
            };
            let detail = (!running.is_empty()).then_some((&details[..], color, room));
            let (below, shown) = row_with_detail(ui, name, theme::now().text, detail, |ui| {
                // From the right.
                for client in self.prefs.simple_clients().into_iter().rev() {
                    let start = Start {
                        client,
                        sub: account.sub.clone(),
                        character_id: character.account_id.clone(),
                    };
                    self.start_button(ui, start, button, name);
                }
            });
            if !stoppable.is_empty() {
                let salt = &character.account_id;
                let place = below.with_min_x(below.right() - STOP + 8.0);
                let spoken = format!("Stop {name}");
                if stop_text(ui, place, Align::Min, "Stop", &spoken, salt) {
                    self.ask_to_stop(ui, stoppable, salt);
                }
            }
            if is_stopping {
                let spoken = format!("Stopping {name}");
                running::stopping(ui, below, &character.account_id, &spoken);
                continue;
            }
            if shown == 2 {
                // Too many to name them one by one.
                let fronts = running
                    .iter()
                    .filter_map(|(c, front)| Some((*c, front.clone()?)));
                let fronts: Vec<_> = fronts.collect();
                let all = (details[2].as_str(), format!("Show the games of {name}"));
                let works = !fronts.is_empty();
                if running_link(ui, below.with_max_x(below.right() - room), all, works).1 {
                    for (client, front) in fronts {
                        self.show_game(client, &front);
                    }
                }
                continue;
            }
            let mut left = below.left();
            for (client, front) in running {
                let place = below.with_min_x(left);
                let (width, clicked) = {
                    let link = (client, show_name(client, name));
                    running_link(ui, place, link, front.is_some())
                };
                left += width;
                if let Some(front) = front.filter(|_| clicked) {
                    self.show_game(client, &front);
                }
            }
        }
    }

    fn asks_to_stop(&self, character: &Character) -> bool {
        let asked = self.asked_to_stop.as_ref();
        let is_asked = |id: &u64| asked.is_some_and(|asked| asked.games.contains(id));
        let mut games = self.running.iter();
        games.any(|g| g.character_id == character.account_id && is_asked(&g.id))
    }

    /// The question, in the place of the character.
    fn stop_row(&mut self, ui: &mut Ui) {
        let (question, explanation) = self.stop_question();
        let detail = Some((&[explanation][..], theme::now().weak_text, 0.0));
        let mut answer = None;
        row_with_detail(ui, &question, theme::now().text, detail, |ui| {
            answer = self.stop_answers(ui);
        });
        self.answer_stop(ui, answer);
    }

    /// The buttons of all characters are as wide, and make room for the longest
    /// name.
    fn button_size(&self, ui: &Ui) -> Vec2 {
        let accounts = self.shown_accounts();
        let characters = accounts.iter().flat_map(|a| &a.characters);
        let names = characters.map(|c| name_width(ui, c.name()));
        let name = names.fold(SMALLEST_NAME, f32::max);
        let count = self.prefs.simple_clients().len().max(1) as f32;
        let gaps = GAP * (count - 1.0) + BEFORE_BUTTONS;
        let width = (ui.available_width() - name - gaps) / count;
        vec2(width.floor().clamp(SMALLEST_BUTTON, BUTTON.x), BUTTON.y)
    }

    fn start_button(&mut self, ui: &mut Ui, start: Start, size: Vec2, character: &str) {
        let client = start.client.name();
        let state = self.start_state(&start);
        let works = state == StartState::Ready && self.can_start();
        let (text, spoken, progress) = match state {
            StartState::Ready => (client.into(), format!("Play {client} as {character}"), None),
            StartState::Waiting => (
                "Waiting…".into(),
                format!("{client} as {character} is waiting"),
                None,
            ),
            StartState::Starting(None) => (
                "Starting…".into(),
                format!("Starting {client} as {character}"),
                None,
            ),
            StartState::Starting(Some(p)) => {
                let percent = format!("{:.0}%", p * 100.0);
                let spoken = format!("Downloading {client}, {percent}");
                (percent, spoken, Some(p))
            }
        };
        let (rect, response) = ui.allocate_exact_size(size, widgets::clicks(works));
        response.widget_info(|| WidgetInfo::labeled(Role::Button, works, &spoken));
        paint(ui, rect, &text, state, works, response.hovered(), progress);
        widgets::focus_ring(ui, &response);
        if !works {
            response.on_hover_text(match state {
                StartState::Starting(_) => &self.busy_text,
                StartState::Waiting => "Starts after the one before it",
                StartState::Ready => "Lodestone is busy with something else",
            });
        } else if response.on_hover_cursor(CursorIcon::PointingHand).clicked()
            && !self.is_second_click(ui)
        {
            self.start(start);
        }
    }

    fn dragonwilds_row(&mut self, ui: &mut Ui) {
        row(ui, Game::Dragonwilds.name(), theme::now().text, |ui| {
            let name = "Play Dragonwilds on Steam";
            if widgets::quiet_button(ui, "Play on Steam", name).clicked() {
                self.open_dragonwilds(ui.ctx());
            }
        });
    }
}

fn plate(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let inside = Margin::symmetric(16, 6);
    widgets::plate().inner_margin(inside).show(ui, content);
    ui.add_space(14.0);
}

fn heading(ui: &mut Ui, name: &str) {
    let size = vec2(ui.available_width(), widgets::ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, name));
    let font = theme::semibold(16.0);
    widgets::line_in(ui, rect, Align::Min, name, font, theme::now().gold);
}

fn name_width(ui: &Ui, name: &str) -> f32 {
    let font = theme::regular(NAME_SIZE);
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(name.into(), font, theme::now().text);
    galley.size().x.ceil().max(1.0)
}

/// A name, and buttons on the right. The name gets the space that the buttons
/// leave.
fn row(ui: &mut Ui, name: &str, color: Color32, buttons: impl FnOnce(&mut Ui)) {
    row_with_detail(ui, name, color, None, buttons);
}

/// Also something small below the name: its texts, its colour, and the space to
/// leave behind it. Of the texts it takes the first that fits. Returns where
/// that is, with that space, and which one it is.
fn row_with_detail(
    ui: &mut Ui,
    name: &str,
    color: Color32,
    detail: Option<(&[String], Color32, f32)>,
    buttons: impl FnOnce(&mut Ui),
) -> (Rect, usize) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.min_rect().height() > ROW {
        let line = Stroke::new(1.0, theme::HAIRLINE);
        ui.painter().hline(rect.x_range(), rect.top(), line);
    }
    // For the keyboard and screen readers the name comes first.
    let label = ui.interact(rect, ui.next_auto_id().with(name), Sense::hover());
    let spoken = match detail {
        Some((texts, ..)) => format!("{name}, {}", texts[0]),
        None => name.to_owned(),
    };
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    let layout = egui::Layout::right_to_left(Align::Center);
    let used = ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        buttons(ui);
        ui.min_rect().left()
    });
    let text = rect.with_max_x(used.inner - BEFORE_BUTTONS);
    let Some((texts, small_color, after)) = detail else {
        widgets::name_in(ui, text, name, NAME_SIZE, color);
        return (text, 0);
    };
    let (above, below) = text
        .shrink2(vec2(0.0, 6.0))
        .split_top_bottom_at_fraction(0.56);
    widgets::name_in(ui, above, name, NAME_SIZE, color);
    let small = theme::regular(14.0);
    let width = |text: &String| {
        let painter = ui.painter();
        let galley = painter.layout_no_wrap(text.clone(), small.clone(), small_color);
        galley.size().x.ceil() + after
    };
    let fits = texts.iter().position(|text| width(text) <= below.width());
    let shown = fits.unwrap_or(texts.len() - 1);
    let detail = &texts[shown];
    let below = below.with_max_x(below.right().min(below.left() + width(detail)));
    let room = below.with_max_x(below.right() - after);
    widgets::line_in(ui, room, Align::Min, detail, small, small_color);
    (below, shown)
}

fn running_games(all: &[RunningGame], character: &Character) -> usize {
    let of_them = |game: &&RunningGame| game.character_id == character.account_id;
    all.iter().filter(of_them).count()
}

/// Makes a text at the left of `place` clickable, such as the name of a client.
/// It comes with its name for screen readers. Returns how wide it is with the
/// comma behind it, and whether it was clicked.
fn running_link(
    ui: &mut Ui,
    place: Rect,
    (text, spoken): (&str, String),
    works: bool,
) -> (f32, bool) {
    let width = |text: String| {
        let color = theme::now().weak_text;
        let galley = ui
            .painter()
            .layout_no_wrap(text, theme::regular(14.0), color);
        galley.size().x
    };
    let (name, step) = (width(text.into()), width(format!("{text}, ")));
    let rect = place.with_max_x((place.left() + name).min(place.right()));
    if !works || !rect.is_positive() {
        return (step, false);
    }
    let link = widgets::area(ui, rect, ("running", &spoken), &spoken);
    if link.hovered() {
        let line = Stroke::new(1.0, theme::now().gold);
        let y = rect.center().y + 9.0;
        ui.painter().hline(rect.x_range(), y, line);
    }
    widgets::focus_ring(ui, &link);
    let clicked = link.clicked();
    link.on_hover_text("Bring it to the front");
    (step, clicked)
}

fn paint(
    ui: &Ui,
    rect: Rect,
    text: &str,
    state: StartState,
    works: bool,
    hot: bool,
    progress: Option<f32>,
) {
    let painter = ui.painter();
    let kind = match (state, works) {
        (StartState::Ready, true) => Kind::Main,
        _ => Kind::Unavailable,
    };
    let color = surface::button(painter, rect, kind, hot);
    if let Some(done) = progress {
        let done = rect.with_max_x(rect.left() + rect.width() * done);
        painter.rect_filled(done, 3.0, theme::now().inner_frame);
    }
    let font = theme::semibold(16.0);
    let galley = widgets::lines(ui, text, font, color, rect.width() - 8.0, 1);
    let at = rect.center() - galley.size() / 2.0;
    painter.galley(at, galley, color);
}
