//! The simple view: every character with its own buttons, for starting several
//! games one after another. No tabs, no news.

use eframe::egui::accesskit::Role;
use eframe::egui::{
    self, Align, CursorIcon, Margin, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo, vec2,
};

use super::app::{LodestoneApp, Start, StartState, Task};
use super::order::Order;
use super::play_panel::show_name;
use super::{theme, widgets};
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
/// With this much, "RuneScape running" fits below a name.
const SMALLEST_NAME: f32 = 124.0;
const NAME_SIZE: f32 = 18.0;
const GRIP: f32 = 44.0;
/// What the buttons leave free for the dots.
const DOTS: f32 = 22.0;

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
                    let mut order = Order::new("simple view");
                    for account in self.accounts.clone() {
                        let rect = plate(ui, |ui| self.account_rows(ui, &account, &order));
                        order.add(&account.sub, rect);
                    }
                    self.finish_order(ui, &order);
                    if self.prefs.show_dragonwilds {
                        plate(ui, |ui| self.dragonwilds_row(ui));
                    }
                });
            });
    }

    fn no_accounts(&mut self, ui: &mut Ui) {
        plate(ui, |ui| {
            row(ui, "Your characters appear here", None, |ui| {
                ui.add_enabled_ui(self.can_act(), |ui| {
                    let text = "Sign in to Jagex";
                    if widgets::button(ui, text, text).clicked() {
                        self.send(Task::Other, Command::AddAccount);
                    }
                });
            });
        });
    }

    fn account_rows(&mut self, ui: &mut Ui, account: &AccountEntry, order: &Order) {
        let line = heading(ui, &account.nickname);
        self.grip(ui, order, grip(line), account);
        if account.needs_sign_in {
            let name = format!("Sign in to {} again", account.nickname);
            row(ui, "Sign-in needed", None, |ui| {
                self.room_for_dots(ui);
                ui.add_enabled_ui(self.can_act(), |ui| {
                    if widgets::button(ui, "Sign in again", &name).clicked() {
                        let sub = account.sub.clone();
                        self.send(Task::Other, Command::ReSignIn { sub });
                    }
                });
            });
            return;
        }
        if account.characters.is_empty() {
            row(ui, "No characters yet", None, |_| {});
        }
        let button = self.button_size(ui);
        let mut characters = Order::new(("simple view", &account.sub));
        for (at, character) in account.characters.iter().enumerate() {
            let name = character.name();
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
            let names: Vec<_> = running.iter().map(|(client, _)| *client).collect();
            let detail = (!names.is_empty()).then(|| format!("{} running", names.join(", ")));
            let (line, below) = row_with_detail(ui, name, detail.as_deref(), |ui| {
                // From the right.
                self.room_for_dots(ui);
                for client in self.prefs.simple_clients().into_iter().rev() {
                    let start = Start {
                        client,
                        sub: account.sub.clone(),
                        character_id: character.account_id.clone(),
                    };
                    self.start_button(ui, start, button, name);
                }
            });
            let mut left = below.left();
            for (client, front) in running {
                let place = below.with_min_x(left);
                let (width, clicked) = running_link(ui, place, client, name, front.is_some());
                left += width;
                if let Some(front) = front.filter(|_| clicked) {
                    self.show_game(client, &front);
                }
            }
            // Its frame stays clear of the name.
            characters.add(&character.account_id, line.expand2(vec2(8.0, 0.0)));
            if self.characters_move(account) {
                // Clear of the button next to it.
                let dots = grip(line).shrink2(vec2(GRIP / 2.0 - 14.0, 0.0));
                self.character_grip(ui, &characters, dots, account, at);
            }
        }
        self.finish_characters(ui, &characters, &account.sub);
    }

    /// The buttons of all characters are as wide, and make room for the longest
    /// name.
    fn button_size(&self, ui: &Ui) -> Vec2 {
        let characters = self.accounts.iter().flat_map(|a| &a.characters);
        let names = characters.map(|c| name_width(ui, c.name()));
        let name = names.fold(SMALLEST_NAME, f32::max);
        let dots = self.accounts.iter().any(|a| self.characters_move(a));
        let dots = if dots { DOTS + GAP } else { 0.0 };
        let count = self.prefs.simple_clients().len().max(1) as f32;
        let gaps = GAP * (count - 1.0) + BEFORE_BUTTONS + dots;
        let width = (ui.available_width() - name - gaps) / count;
        vec2(width.floor().clamp(SMALLEST_BUTTON, BUTTON.x), BUTTON.y)
    }

    /// All buttons end at the same line, also where there is nothing to move.
    fn room_for_dots(&self, ui: &mut Ui) {
        if self.accounts.iter().any(|a| self.characters_move(a)) {
            ui.add_space(DOTS);
        }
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
        ui.add_enabled_ui(works, |ui| {
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, works, &spoken));
            paint(ui, rect, &text, state, works, response.hovered(), progress);
            widgets::focus_ring(ui, &response);
            let why = match state {
                StartState::Starting(_) => &self.busy_text,
                StartState::Waiting => "Starts after the one before it",
                StartState::Ready => "Lodestone is busy with something else",
            };
            let response = response.on_disabled_hover_text(why);
            if works && response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.start(start);
            }
        });
    }

    fn dragonwilds_row(&mut self, ui: &mut Ui) {
        row(ui, Game::Dragonwilds.name(), None, |ui| {
            self.room_for_dots(ui);
            let name = "Play Dragonwilds on Steam";
            if widgets::quiet_button(ui, "Play on Steam", name).clicked() {
                self.open_dragonwilds(ui.ctx());
            }
        });
    }
}

fn plate(ui: &mut Ui, content: impl FnOnce(&mut Ui)) -> Rect {
    let inside = Margin::symmetric(16, 6);
    let shown = widgets::plate().inner_margin(inside).show(ui, content);
    ui.add_space(14.0);
    shown.response.rect
}

fn heading(ui: &mut Ui, name: &str) -> Rect {
    let size = vec2(ui.available_width(), widgets::ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, name));
    let font = theme::semibold(16.0);
    let text = rect.with_max_x(rect.right() - GRIP);
    widgets::line_in(ui, text, Align::Min, name, font, theme::GOLD);
    rect
}

/// The place of the grip in a line: into the edge of the plate.
fn grip(line: Rect) -> Rect {
    line.with_min_x(line.right() - GRIP)
        .translate(vec2(16.0, 0.0))
}

fn name_width(ui: &Ui, name: &str) -> f32 {
    let font = theme::regular(NAME_SIZE);
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(name.into(), font, theme::TEXT);
    galley.size().x.ceil().max(1.0)
}

/// A name, something small below it, and buttons on the right. The name gets
/// the space that the buttons leave.
fn row(ui: &mut Ui, name: &str, detail: Option<&str>, buttons: impl FnOnce(&mut Ui)) -> Rect {
    row_with_detail(ui, name, detail, buttons).0
}

/// Also returns where the small text is.
fn row_with_detail(
    ui: &mut Ui,
    name: &str,
    detail: Option<&str>,
    buttons: impl FnOnce(&mut Ui),
) -> (Rect, Rect) {
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.min_rect().height() > ROW {
        let line = Stroke::new(1.0, theme::HAIRLINE);
        ui.painter().hline(rect.x_range(), rect.top(), line);
    }
    // For the keyboard and screen readers the name comes first.
    let label = ui.interact(rect, ui.next_auto_id().with(name), Sense::hover());
    let spoken = [Some(name), detail].into_iter().flatten();
    let spoken = spoken.collect::<Vec<_>>().join(", ");
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    let layout = egui::Layout::right_to_left(Align::Center);
    let used = ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        buttons(ui);
        ui.min_rect().left()
    });
    let text = rect.with_max_x(used.inner - BEFORE_BUTTONS);
    // Only the widest letters need this, and only next to many buttons.
    let fits = (text.width() / name_width(ui, name)).clamp(0.7, 1.0);
    let font = theme::regular((NAME_SIZE * fits).floor());
    let Some(detail) = detail else {
        widgets::line_in(ui, text, Align::Min, name, font, theme::TEXT);
        return (rect, text);
    };
    let (above, below) = text
        .shrink2(vec2(0.0, 6.0))
        .split_top_bottom_at_fraction(0.56);
    widgets::line_in(ui, above, Align::Min, name, font, theme::TEXT);
    let small = theme::regular(14.0);
    widgets::line_in(ui, below, Align::Min, detail, small, theme::WEAK_TEXT);
    (rect, below)
}

/// Makes the name of a client at the left of `place` clickable. Returns how
/// wide it is with the comma behind it, and whether it was clicked.
fn running_link(
    ui: &mut Ui,
    place: Rect,
    client: &str,
    character: &str,
    works: bool,
) -> (f32, bool) {
    let width = |text: String| {
        let color = theme::WEAK_TEXT;
        let galley = ui
            .painter()
            .layout_no_wrap(text, theme::regular(14.0), color);
        galley.size().x
    };
    let (name, step) = (width(client.into()), width(format!("{client}, ")));
    let rect = place.with_max_x((place.left() + name).min(place.right()));
    if !works || !rect.is_positive() {
        return (step, false);
    }
    let spoken = show_name(client, character);
    let link = widgets::area(ui, rect, ("running", client, character), &spoken);
    if link.hovered() {
        let line = Stroke::new(1.0, theme::GOLD);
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
    let painter = widgets::undimmed(ui);
    let (fill, color) = match (state, works) {
        (StartState::Ready, true) if hot => (theme::BRIGHT_GOLD, theme::DARK_TEXT),
        (StartState::Ready, true) => (theme::GOLD, theme::DARK_TEXT),
        _ => (theme::FIXED_STROKE, theme::TEXT),
    };
    painter.rect_filled(rect, 3.0, fill);
    if let Some(done) = progress {
        let done = rect.with_max_x(rect.left() + rect.width() * done);
        painter.rect_filled(done, 3.0, theme::INNER_FRAME);
    }
    let font = theme::semibold(16.0);
    let galley = widgets::lines(ui, text, font, color, rect.width() - 8.0, 1);
    let at = rect.center() - galley.size() / 2.0;
    painter.galley(at, galley, color);
}
