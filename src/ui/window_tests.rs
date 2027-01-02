//! Drives the window without a screen, the way a mouse, a keyboard and a
//! screen reader would.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::accesskit::{Action, ActionRequest, Live, Role, Toggled};
use eframe::egui::{
    self, Color32, Key, Modifiers, Rect, Shape, Vec2, ViewportCommand, ViewportEvent, ViewportId,
    vec2,
};
use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu::InstanceFlags;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::wgpu::default_wgpu_setup;
use tempfile::TempDir;
use url::Url;

use super::app::{
    AlreadyOpen, Feed, LodestoneApp, Parts, Picture, Reopen, SIMPLE_SIZE, START_SIZE as SIZE, Task,
};
use super::{surface, theme};
use crate::auth::api::Character;
use crate::clients::Client;
use crate::clients::ahead::{State, Stopper, Why};
use crate::clients::download::{DownloadError, HttpWeb, Reply, Web};
use crate::clients::game_log::{Cause, End, Ending, Logs};
use crate::clients::launch::{Front, Stop};
use crate::clients::rs3::World;
use crate::clients::wrapper::Wrapper;
use crate::controller::{Command, Event};
use crate::feeds::loader::{Got, Loader, Piece, Sources};
use crate::feeds::news::Post;
use crate::feeds::update::Version;
use crate::feeds::{ACCOUNT_SETTINGS, Game};
use crate::feeds::{servers, update};
use crate::gamepad::{Gamepad, Press};
use crate::gods::{God, GodStyle, GodWall};
use crate::graphics::Found;
use crate::play_button::{Look, PlayButton, Renewal, Speed};
use crate::preferences::{Background, Chosen, Lost, Preferences, Theme};
use crate::settings::AccountEntry;
use crate::shortcut::Wish;
use crate::startup::Startup;
use crate::steam::Steam;
use crate::tray::{Asked, Offer, Tray};
use crate::update::{Update, UpdateError, Updater};

/// Without the debug layer that a build for tests switches on. On Windows, a
/// message of Direct3D's layer now and then ended the whole run.
fn renderer() -> WgpuSetup {
    let mut setup = default_wgpu_setup();
    if let WgpuSetup::CreateNew(new) = &mut setup {
        new.instance_descriptor.flags = InstanceFlags::empty();
    }
    setup
}

/// The internet as the window sees it. Fields can change while it runs.
#[derive(Clone, Default)]
struct FakeWeb {
    offline: Arc<Mutex<bool>>,
    notice: Arc<Mutex<String>>,
    /// When the notice was written.
    written: Arc<Mutex<Option<String>>>,
    /// The game servers whose names start like this don't answer.
    silent: Arc<Mutex<Vec<&'static str>>>,
    /// The newest Lodestone, such as "v1.2.3".
    newest: Arc<Mutex<Option<String>>>,
}

impl Web for FakeWeb {
    fn get(&self, url: &Url, _: u64, _: &dyn Fn(u64)) -> Result<Reply, DownloadError> {
        let answer = |body: String| Reply {
            body: body.into_bytes(),
            ..Default::default()
        };
        if *self.offline.lock().unwrap() {
            return Err(DownloadError::Http("offline".into()));
        }
        if url.as_str() == Game::OldSchool.notice() {
            return Ok(Reply {
                last_modified: self.written.lock().unwrap().clone(),
                ..answer(self.notice.lock().unwrap().clone())
            });
        }
        if url.as_str() == servers::WORLD_LIST {
            return Ok(Reply {
                body: worlds(),
                ..Default::default()
            });
        }
        if url.as_str() == servers::TOTAL {
            return Ok(answer(TOTAL.into()));
        }
        if url.as_str() == update::LATEST
            && let Some(tag) = self.newest.lock().unwrap().as_ref()
        {
            return Ok(answer(format!(r#"{{"tag_name":"{tag}"}}"#)));
        }
        if url.path().contains("news") {
            let item = |n: usize| {
                format!(
                    "<item><title>Post {n}</title><pubDate>Mon, {n} Dec 2026 00:00:00 GMT\
                     </pubDate><link>https://example.com/{n}</link></item>"
                )
            };
            let items: String = (1..=13).map(item).collect();
            return Ok(answer(format!("<rss><channel>{items}</channel></rss>")));
        }
        Err(DownloadError::Http("nothing here".into()))
    }
    fn head(&self, _: &Url) -> Result<Reply, DownloadError> {
        unreachable!()
    }
}

mod graphics;
mod groups;
mod outside;
mod pad;
mod readme;
mod ready;
mod runescape;
mod running;
mod steam;
mod stray;

const TOTAL: &str = "jQuery000000000000000_0000000000(131782);";

fn worlds() -> Vec<u8> {
    servers::world_list(&[
        ("oldschool1.runescape.com", 30_000),
        ("oldschool2.runescape.com", 30_000),
        ("oldschool3.runescape.com", 30_000),
        ("oldschool4.runescape.com", 18_472),
    ])
}

struct Window {
    harness: Harness<'static, LodestoneApp>,
    events: Sender<Event>,
    commands: Receiver<Command>,
    opened: Arc<Mutex<Vec<String>>>,
    web: FakeWeb,
    /// What a look at the graphics cards finds.
    graphics: Arc<Mutex<Found>>,
    startup: FakeStartup,
    tray: FakeTray,
    gamepad: FakeGamepad,
    made: Made,
    updater: Arc<FakeUpdater>,
    reopen: Reopen,
    stopper: Stopper,
    /// Started by something else.
    has_rs3_open: Arc<AtomicBool>,
    has_steam_open: Arc<AtomicBool>,
    /// What the calendar says.
    today: Rc<Cell<i64>>,
    dir: TempDir,
}

/// Friday 1 January 2027, as `PlayButton` counts days.
const FRIDAY: i64 = 20_819;

/// Every step waits until the test lets it go, with how it ends.
#[derive(Default)]
struct FakeUpdater {
    received: Mutex<f32>,
    fetched: Mutex<Option<Result<(), UpdateError>>>,
    installed: Mutex<Option<Result<(), UpdateError>>>,
    installs: AtomicUsize,
}

fn wait_for<T>(answer: &Mutex<Option<T>>, meanwhile: impl Fn()) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(answer) = answer.lock().unwrap().take() {
            return answer;
        }
        assert!(Instant::now() < end, "nobody answers");
        meanwhile();
        std::thread::sleep(Duration::from_millis(2));
    }
}

impl Updater for FakeUpdater {
    fn fetch(&self, version: Version, received: &dyn Fn(f32)) -> Result<Update, UpdateError> {
        wait_for(&self.fetched, || received(*self.received.lock().unwrap()))?;
        Ok(Update {
            version,
            file: "new".into(),
            sha256: String::new(),
            list: PathBuf::new(),
        })
    }
    fn install(&self, _: &Update) -> Result<(), UpdateError> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        wait_for(&self.installed, || {})
    }
}

/// The shortcuts.
type Made = Arc<Mutex<Vec<(String, Wish)>>>;

/// Whether the icon is there, and what the user does with it.
#[derive(Clone, Default)]
struct FakeTray(
    Arc<Mutex<bool>>,
    Arc<Mutex<Vec<Asked>>>,
    Arc<Mutex<Vec<Offer>>>,
    /// There is none, as on a Mac.
    Arc<AtomicBool>,
);

impl Tray for FakeTray {
    fn has_icon(&self) -> bool {
        !self.3.load(Ordering::SeqCst)
    }
    fn show(&mut self) -> bool {
        *self.0.lock().unwrap() = true;
        true
    }
    fn hide(&mut self) {
        *self.0.lock().unwrap() = false;
    }
    fn offer(&mut self, all: Vec<Offer>) {
        *self.2.lock().unwrap() = all;
    }
    fn asked(&mut self) -> Option<Asked> {
        self.1.lock().unwrap().pop()
    }
}

/// Whether it listens, and what is pressed.
#[derive(Clone, Default)]
struct FakeGamepad(Arc<AtomicBool>, Arc<Mutex<Vec<Press>>>);

impl Gamepad for FakeGamepad {
    fn listen(&mut self, on: bool) {
        self.0.store(on, Ordering::SeqCst);
    }
    fn pressed(&mut self) -> Option<Press> {
        let mut all = self.1.lock().unwrap();
        (self.0.load(Ordering::SeqCst) && !all.is_empty()).then(|| all.remove(0))
    }
}

/// The system's list, or an error for one that can't be changed.
#[derive(Clone, Default)]
struct FakeStartup(Arc<Mutex<bool>>, Arc<Mutex<bool>>);

impl Startup for FakeStartup {
    fn is_on(&self) -> bool {
        *self.0.lock().unwrap()
    }
    fn set(&self, on: bool) -> std::io::Result<()> {
        if *self.1.lock().unwrap() {
            return Err(std::io::Error::other("not allowed"));
        }
        *self.0.lock().unwrap() = on;
        Ok(())
    }
}

impl Window {
    fn new() -> Self {
        let web = FakeWeb::default();
        Self::with(web.clone(), web, SIZE)
    }

    fn with(web: FakeWeb, source: impl Web + 'static, size: Vec2) -> Self {
        Self::remembering(web, source, size, &Preferences::default())
    }

    /// Opened when an earlier run had saved `prefs`.
    fn remembering(
        web: FakeWeb,
        source: impl Web + 'static,
        size: Vec2,
        prefs: &Preferences,
    ) -> Self {
        Self::finding(web, source, size, &serde_json::to_vec(prefs).unwrap())
    }

    /// Opened with this in the file of an earlier run.
    fn finding(web: FakeWeb, source: impl Web + 'static, size: Vec2, saved: &[u8]) -> Self {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("window.json");
        std::fs::write(&path, saved).unwrap();
        let (prefs, lost_prefs) = Preferences::load(&path);
        let (command_sender, commands) = channel();
        let (events, event_receiver) = channel();
        let opened: Arc<Mutex<Vec<String>>> = Arc::default();
        let graphics: Arc<Mutex<Found>> = Arc::default();
        let has_rs3_open = Arc::new(AtomicBool::new(false));
        let has_steam_open = Arc::new(AtomicBool::new(false));
        let sources = Sources {
            web: Box::new(source),
            answers: {
                let silent = web.silent.clone();
                Box::new(move |host| !silent.lock().unwrap().iter().any(|s| host.starts_with(s)))
            },
            cache: dir.path().join("cache"),
            walls: dir.path().join("walls"),
            logs: Logs::new(dir.path().join("logs"), dir.path()),
            failing: Default::default(),
            game_files: dir.path().join("RuneScape"),
            has_rs3_open: {
                let is_open = has_rs3_open.clone();
                Box::new(move |_| is_open.load(Ordering::Relaxed))
            },
            steam: Steam {
                folders: vec![dir.path().join("Steam")],
                exe: dir.path().join("Lodestone"),
                options: "",
                settings: dir.path().to_owned(),
                is_open: {
                    let is_open = has_steam_open.clone();
                    Box::new(move || is_open.load(Ordering::Relaxed))
                },
            },
            graphics: {
                let graphics = graphics.clone();
                Box::new(move || graphics.lock().unwrap().clone())
            },
        };
        let startup = FakeStartup::default();
        let tray = FakeTray::default();
        let gamepad = FakeGamepad::default();
        let made: Made = Arc::default();
        let updater = Arc::new(FakeUpdater::default());
        let reopen = Reopen::default();
        let stopper = Stopper::default();
        let today = Rc::new(Cell::new(FRIDAY));
        let parts = Parts {
            today: {
                let today = today.clone();
                Box::new(move || today.get())
            },
            less_motion: Default::default(),
            // Most tests are about a Lodestone that can't replace itself.
            updater: None,
            updated_by_system: false,
            reopen: reopen.clone(),
            updated: None,
            has_graphics: true,
            startup: Box::new(startup.clone()),
            tray: Some(Box::new(tray.clone())),
            gamepad: Box::new(gamepad.clone()),
            wish: None,
            shortcuts: {
                let made = made.clone();
                Some(Arc::new(move |name: &str, wish: &Wish| {
                    if name.starts_with("Lone Pine") {
                        return Err(std::io::Error::other("no room"));
                    }
                    made.lock().unwrap().push((name.to_owned(), wish.clone()));
                    Ok(format!("{name} 2"))
                }))
            },
            commands: command_sender,
            events: event_receiver,
            loader: Loader::new(sources, || {}),
            logs: dir.path().join("logs"),
            finish: Default::default(),
            stopper: stopper.clone(),
            preferences: path,
            prefs,
            lost_prefs,
            open_address: {
                let opened = opened.clone();
                Arc::new(move |address| {
                    opened.lock().unwrap().push(address.to_owned());
                    Ok(())
                })
            },
        };
        let harness = Harness::builder()
            .with_size(size)
            .with_max_steps(60)
            .wgpu_setup(renderer())
            .build_eframe(|cc| LodestoneApp::new(&cc.egui_ctx, parts));
        let mut window = Self {
            harness,
            events,
            commands,
            opened,
            web,
            graphics,
            startup,
            tray,
            gamepad,
            made,
            updater,
            reopen,
            stopper,
            has_rs3_open,
            has_steam_open,
            today,
            dir,
        };
        window.settle();
        window
    }

    /// Until everything that was asked for has come or failed.
    fn settle(&mut self) {
        let end = Instant::now() + Duration::from_secs(40);
        loop {
            self.harness.run_steps(3);
            let app = self.harness.state();
            let waits = app.loader.is_waiting()
                || app.wall_wanted.is_some() && !app.prefs.simple_view
                || !app.previews.contains_key(&Background::Castle)
                || app
                    .pictures
                    .values()
                    .chain(app.previews.values())
                    .any(|p| matches!(p, Picture::Loading));
            if !waits {
                break;
            }
            assert!(Instant::now() < end, "still loading");
            std::thread::sleep(Duration::from_millis(5));
        }
        // A message is only visible in the frame after it was made.
        self.harness.run_steps(3);
    }

    fn tell(&mut self, events: impl IntoIterator<Item = Event>) {
        for event in events {
            self.events.send(event).unwrap();
        }
        self.harness.run_steps(3);
    }

    fn with_accounts(mut self) -> Self {
        self.tell([Event::AccountsChanged(accounts()), Event::Idle]);
        self
    }

    fn click(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.harness.run_steps(4);
    }

    /// For what may be further down on a page.
    fn scroll_and_click(&mut self, name: &str) {
        self.harness.get_by_label(name).scroll_to_me();
        self.settle();
        self.click(name);
    }

    fn press(&mut self, key: Key) {
        self.harness.key_press(key);
        self.harness.run_steps(4);
    }

    fn sees(&self, text: &str) -> bool {
        self.harness.query_all_by_label_contains(text).count() > 0
    }

    /// The addresses opened so far; waits until there are `count`.
    fn opened(&self, count: usize) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(10);
        while self.opened.lock().unwrap().len() < count && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.opened.lock().unwrap().clone()
    }

    fn preferences(&self) -> Preferences {
        self.harness.state().saver.finish(Duration::from_secs(20));
        Preferences::load(&self.dir.path().join("window.json")).0
    }
}

fn accounts() -> Vec<AccountEntry> {
    let account = |sub: &str, name: &str, characters: &[&str], needs_sign_in| AccountEntry {
        sub: sub.into(),
        nickname: name.into(),
        characters: characters
            .iter()
            .map(|c| Character {
                account_id: format!("{sub}-{c}"),
                display_name: (*c).into(),
            })
            .collect(),
        needs_sign_in,
    };
    vec![
        account("a", "Main#1234", &["Stonecutter", "Copperling"], false),
        account("b", "Ironman#5678", &["Lone Pine"], false),
        account("c", "Old one#9012", &["Rusty Nail"], true),
    ]
}

fn ended(id: u64, ending: Ending, cause: Option<Cause>) -> Event {
    let end = End {
        seconds: 750,
        ending,
        cause,
    };
    Event::GameClosed { id, end }
}

fn closed(id: u64) -> Event {
    ended(id, Ending::Normal, None)
}

fn start(sub: &str, character: &str) -> Command {
    Command::LaunchRuneLite {
        sub: sub.into(),
        character_id: format!("{sub}-{character}"),
        jar: None,
        wrapper: Wrapper::default(),
    }
}

#[test]
fn the_window_of_a_second_lodestone_has_room_for_its_button() {
    for is_shortcut in [false, true] {
        let harness = Harness::builder()
            .with_size(AlreadyOpen::SIZE)
            .wgpu_setup(renderer())
            .build_eframe(|cc| AlreadyOpen::new(cc, is_shortcut));
        let button = harness.get_by_label("Close").rect();
        let below = AlreadyOpen::SIZE[1] - button.bottom();
        assert!((16.0..24.0).contains(&below), "{below} below the button");
    }
}

#[test]
fn first_start_offers_to_sign_in() {
    let mut w = Window::new();
    // Nothing can start until the worker is ready.
    let button = w.harness.get_by_label("Sign in to Jagex");
    assert!(button.accesskit_node().is_disabled());
    w.tell([Event::AccountsChanged(vec![]), Event::Idle]);
    w.click("Sign in to Jagex");
    assert_eq!(w.commands.try_recv(), Ok(Command::AddAccount));
}

#[test]
fn play_starts_the_chosen_character_and_remembers_it() {
    let mut w = Window::new().with_accounts();
    w.click("Play");
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
    w.tell([Event::Idle]);

    w.click("Character: Stonecutter, Main#1234");
    w.click("Lone Pine");
    assert!(w.harness.query_by_label("Copperling").is_none(), "closes");
    w.click("Play");
    assert_eq!(w.commands.try_recv(), Ok(start("b", "Lone Pine")));
    let chosen = &w.preferences().chosen[&Game::OldSchool];
    assert_eq!(chosen.sub, "b");

    // Each tab has its own character.
    w.tell([Event::Idle]);
    w.click("RuneScape");
    assert!(w.sees("Character: Stonecutter, Main#1234"));
    w.click("Play");
    let rs3 = Command::LaunchRs3 {
        sub: "a".into(),
        character_id: "a-Stonecutter".into(),
        world: World::Live,
        wrapper: Wrapper::default(),
    };
    assert_eq!(w.commands.try_recv(), Ok(rs3));
    assert_eq!(w.preferences().game, Game::RuneScape);
}

#[test]
fn a_chosen_character_that_is_gone_gives_way_to_another() {
    let mut w = Window::new().with_accounts();
    w.click("Character: Stonecutter, Main#1234");
    w.click("Lone Pine");
    let mut fewer = accounts();
    fewer.remove(1);
    w.tell([Event::AccountsChanged(fewer)]);
    assert!(w.sees("Character: Stonecutter, Main#1234"));
    let only_old = vec![accounts().remove(2)];
    w.tell([Event::AccountsChanged(only_old)]);
    w.click("Sign in again");
    let again = Command::ReSignIn { sub: "c".into() };
    assert_eq!(w.commands.try_recv(), Ok(again));
}

#[test]
fn nothing_of_a_removed_account_is_remembered() {
    let mut w = Window::new().with_accounts();
    w.click("Character: Stonecutter, Main#1234");
    w.click("Lone Pine");
    assert_eq!(w.preferences().chosen.len(), 1);
    let mut fewer = accounts();
    fewer.remove(1);
    w.tell([Event::AccountsChanged(fewer)]);
    assert!(w.preferences().chosen.is_empty());
}

#[test]
fn a_background_that_cannot_load_at_start_gives_way_but_stays_chosen() {
    for background in [
        Background::Official,
        Background::OfficialTorches,
        Background::Own,
    ] {
        let prefs = Preferences {
            background,
            own_picture: Some("holiday.jpg".into()),
            ..Default::default()
        };
        let web = FakeWeb::default();
        let w = Window::remembering(web.clone(), web, SIZE, &prefs);
        let app = w.harness.state();
        assert_eq!(app.wall_shown(), None);
        assert_eq!(w.preferences().background, background);
    }
}

#[test]
fn a_lost_picture_can_be_chosen_again() {
    let prefs = Preferences {
        own_picture: Some("holiday.jpg".into()),
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs);
    w.harness.state_mut().choose_wall(Background::Own);
    w.settle();
    assert!(w.sees("Your picture is gone or damaged"));
    assert_eq!(w.preferences().own_picture, None);
    assert_eq!(w.preferences().background, Background::Plain);
}

#[test]
fn a_later_choice_wins_from_a_slow_picture() {
    let mut w = Window::new();
    let photo = w.dir.path().join("holiday.png");
    image::RgbImage::new(1600, 1000).save(&photo).unwrap();
    let app = w.harness.state_mut();
    app.use_picture(photo);
    app.choose_wall(Background::Ruin);
    let end = Instant::now() + Duration::from_secs(30);
    while w.harness.state().copying_wall {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
        w.harness.run_steps(1);
    }
    w.settle();
    assert_eq!(w.harness.state().wall_shown(), Some(Background::Ruin));
    let saved = w.preferences();
    assert_eq!(saved.background, Background::Ruin);
    assert_eq!(saved.own_picture.as_deref(), Some("holiday.png"));
}

#[test]
fn the_news_scrolls_along_with_the_keyboard() {
    let mut w = Window::new();
    let screen = w.harness.ctx.content_rect();
    let mut seen = 0;
    for _ in 0..40 {
        w.press(Key::Tab);
        w.harness.run_steps(20);
        for n in 1..=6 {
            let name = format!("Post {n}, {n} December 2026");
            let Some(post) = w.harness.query_by_label(&name) else {
                continue;
            };
            if post.accesskit_node().is_focused() {
                seen += 1;
                assert!(screen.contains_rect(post.rect()), "{name}");
            }
        }
    }
    assert!(seen >= 6, "{seen}");
}

#[test]
fn the_news_scrolls_along_with_the_arrow_keys() {
    let mut w = Window::new();
    let name = |n: usize| format!("Post {n}, {n} December 2026");
    let (from, to) = (name(2), name(5));
    w.harness.get_by_label(&from).focus();
    w.harness.run_steps(20);
    w.press(Key::ArrowDown);
    w.harness.run_steps(20);
    let below = w.harness.get_by_label(&to);
    assert!(below.accesskit_node().is_focused());
    let screen = w.harness.ctx.content_rect();
    assert!(screen.contains_rect(below.rect()));
}

#[test]
fn a_file_chosen_while_a_game_starts_changes_nothing_on_play() {
    let mut w = Window::new().with_accounts();
    w.click("Play");
    let set = || Command::SetRuneLiteApp {
        path: Some("/data/other".into()),
    };
    w.harness.state_mut().send_or_queue(set());
    w.tell([Event::Progress(0.5)]);
    assert!(w.sees("Downloading 50%"));
    w.tell([Event::Error("It failed".into()), Event::Idle]);
    assert!(w.sees("It failed"));
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
    assert_eq!(w.commands.try_recv(), Ok(set()));
}

fn simple(web: FakeWeb) -> Window {
    let prefs = Preferences {
        simple_view: true,
        ..Default::default()
    };
    Window::remembering(web.clone(), web, SIMPLE_SIZE, &prefs).with_accounts()
}

#[test]
fn the_simple_view_is_one_click_away_and_remembered() {
    let mut w = Window::new().with_accounts();
    w.click("Quick launch");
    assert!(w.preferences().simple_view);
    assert!(!w.sees("Recent updates"));
    w.click("Home");
    assert!(!w.preferences().simple_view);
    assert!(w.sees("Character: Stonecutter, Main#1234"));
}

#[test]
fn the_simple_view_loads_no_news() {
    let mut w = simple(FakeWeb::default());
    assert!(w.harness.state().news.is_empty());
    w.click("Home");
    w.settle();
    assert!(w.sees("Post 1"));
}

#[test]
fn several_games_can_be_started_in_a_row() {
    let mut w = simple(FakeWeb::default());
    w.click("Play RuneLite as Stonecutter");
    w.click("Play RuneLite as Lone Pine");
    w.click("Play RuneScape as Copperling");
    assert!(w.sees("Starting RuneLite as Stonecutter"));
    assert!(w.sees("RuneLite as Lone Pine is waiting"));
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
    assert!(w.commands.try_recv().is_err(), "one at a time");

    // The second still starts when the first fails, and the reason stays.
    w.tell([Event::Error("It failed".into()), Event::Idle]);
    assert!(w.sees("It failed"));
    assert_eq!(w.commands.try_recv(), Ok(start("b", "Lone Pine")));
    assert!(w.sees("Starting RuneLite as Lone Pine"));
    assert!(w.sees("Play RuneLite as Stonecutter"));
    w.tell([Event::Info("Launched Lone Pine".into())]);
    assert!(w.sees("It failed"), "still readable");
    w.tell([Event::Error("This too".into())]);
    assert!(w.sees("It failed") && w.sees("This too"));

    // A file chosen meanwhile has an end of its own.
    let set = || Command::SetRuneLiteApp {
        path: Some("/data/other".into()),
    };
    w.harness.state_mut().send_or_queue(set());
    assert_eq!(w.commands.try_recv(), Ok(set()));
    w.tell([Event::Idle]);
    assert!(w.commands.try_recv().is_err());
    assert!(w.sees("RuneScape as Copperling is waiting"));
    w.tell([Event::Idle]);
    let rs3 = Command::LaunchRs3 {
        sub: "a".into(),
        character_id: "a-Copperling".into(),
        world: World::Live,
        wrapper: Wrapper::default(),
    };
    assert_eq!(w.commands.try_recv(), Ok(rs3));
    w.tell([Event::Idle]);
    assert!(w.sees("Play RuneScape as Copperling"));
    assert!(w.commands.try_recv().is_err());
}

/// The accounts' grips on screen, from top to bottom.
fn grips(w: &Window) -> Vec<String> {
    let mut all = all_grips(w);
    all.retain(|name| name.contains('#'));
    all
}

fn character_grips(w: &Window) -> Vec<String> {
    let mut all = all_grips(w);
    all.retain(|name| !name.contains('#'));
    all
}

fn all_grips(w: &Window) -> Vec<String> {
    let mut grips: Vec<_> = w
        .harness
        .query_all_by_label_contains("Move ")
        .map(|n| (n.rect().top(), n.accesskit_node().label().unwrap()))
        .collect();
    grips.sort_by(|a, b| a.0.total_cmp(&b.0));
    grips.into_iter().map(|(_, name)| name).collect()
}

/// Drags from one grip to just past the middle of what is at the other.
fn drag(w: &mut Window, from: &str, to: &str, end: impl FnOnce(&mut Window)) {
    let from = w.harness.get_by_label(from).rect().center();
    let to = w.harness.get_by_label(to).rect().center();
    // The plates in Quick launch are higher than their grips.
    let to = to + vec2(0.0, if to.y > from.y { 120.0 } else { -20.0 });
    w.harness.hover_at(from);
    w.harness.run_steps(2);
    w.harness.drag_at(from);
    w.harness.run_steps(2);
    for step in 1..=4 {
        w.harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        w.harness.run_steps(2);
    }
    end(w);
    w.harness.drop_at(to);
    w.harness.run_steps(4);
}

/// The accounts and characters of Quick launch, from top to bottom.
fn in_simple_view(w: &Window) -> Vec<String> {
    let names = accounts().into_iter().flat_map(|a| {
        let characters = a.characters.into_iter().map(|c| c.display_name);
        std::iter::once(a.nickname).chain(characters)
    });
    let mut found: Vec<_> = names
        .filter_map(|name| {
            let node = w.harness.query_by_label(&name)?;
            Some((node.rect().top(), name))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn characters_can_be_hidden_in_both_views() {
    let mut w = simple(FakeWeb::default());
    open_settings(&mut w, "Characters");
    w.click("Show Stonecutter");
    w.click("Show Lone Pine");
    w.press(Key::Escape);
    // Its only one is hidden, so the account is too.
    let shown = ["Main#1234", "Copperling", "Old one#9012"];
    assert_eq!(in_simple_view(&w), shown);
    // The worker still has them, and that changes nothing.
    w.tell([Event::AccountsChanged(accounts()), Event::Idle]);
    assert_eq!(in_simple_view(&w), shown);

    // Also after a restart, and Play goes to one that is there.
    let prefs = w.preferences();
    let mut w = Window::remembering(w.web.clone(), w.web.clone(), SIZE, &prefs).with_accounts();
    w.click("Home");
    w.click("Character: Copperling, Main#1234");
    assert!(!w.sees("Stonecutter") && !w.sees("Lone Pine"));
    w.press(Key::Escape);
    w.click("Play");
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Copperling")));
    w.tell([Event::Idle]);
    // Every account can still be managed.
    w.click("Accounts");
    assert!(w.sees("Ironman#5678: Manage"));
    w.press(Key::Escape);

    open_settings(&mut w, "Characters");
    w.click("Show Stonecutter");
    w.press(Key::Escape);
    w.click("Quick launch");
    let shown = ["Main#1234", "Stonecutter", "Copperling", "Old one#9012"];
    assert_eq!(in_simple_view(&w), shown);

    // Nothing of a removed account stays behind.
    w.tell([Event::AccountsChanged(vec![accounts().remove(0)])]);
    assert!(w.preferences().hidden_characters.is_empty());
}

#[test]
fn an_account_that_went_while_lodestone_closed_is_forgotten_at_the_next_start() {
    let gone = Chosen {
        sub: "gone".into(),
        character_id: "1".into(),
    };
    let prefs = Preferences {
        chosen: [(Game::OldSchool, gone)].into(),
        account_order: vec!["b".into(), "gone".into()],
        character_order: [("gone".into(), vec!["1".into()])].into(),
        hidden_characters: [("gone".into(), ["1".into()].into())].into(),
        ..Default::default()
    };
    let web = FakeWeb::default();
    let w = Window::remembering(web.clone(), web, SIZE, &prefs).with_accounts();
    let kept = Preferences {
        account_order: vec!["b".into()],
        ..Default::default()
    };
    assert_eq!(w.preferences(), kept);
}

#[test]
fn choices_that_cannot_be_read_are_not_lost_in_silence() {
    let web = FakeWeb::default();
    let w = Window::finding(web.clone(), web, SIZE, b"{\"news_count\":");
    assert!(w.sees("The old file is kept as window.json.bad"));
    assert!(!Window::new().sees("window.json.bad"));
}

#[test]
fn choices_survive_a_lost_list_of_accounts() {
    let prefs = Preferences {
        account_order: vec!["b".into(), "a".into()],
        hidden_characters: [("b".into(), ["1".into()].into())].into(),
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs);
    // The file with the accounts was damaged, so they are added again.
    w.tell([Event::AccountsChanged(vec![]), Event::Idle]);
    assert_eq!(w.preferences(), prefs);
    let one_by_one = accounts();
    w.tell([Event::AccountsChanged(one_by_one[..1].to_vec())]);
    assert_eq!(w.preferences(), prefs);
    w.tell([Event::AccountsChanged(one_by_one[..2].to_vec())]);
    assert_eq!(w.preferences(), prefs);
    // One that is removed now is forgotten.
    w.tell([Event::AccountsChanged(one_by_one[..1].to_vec())]);
    assert_eq!(w.preferences().account_order, ["a"]);
    assert!(w.preferences().hidden_characters.is_empty());
}

#[test]
fn a_game_that_stops_at_once_is_not_silent() {
    let mut w = Window::new().with_accounts();
    let game = |id| Event::GameStarted {
        character_id: "b-Lone Pine".into(),
        id,
        character: "Lone Pine".into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    };
    let failed = |id| Event::GameClosed {
        id,
        end: End {
            seconds: 3,
            ending: Ending::ByItself,
            cause: None,
        },
    };
    w.tell([game(1), failed(1)]);
    assert!(w.sees("RuneLite stopped by itself"));
    assert!(w.sees("Lone Pine, right after the start."));
    // A second one doesn't hide the first.
    w.tell([Event::Error("Main needs to sign in again".into())]);
    w.tell([game(2), failed(2)]);
    assert!(w.sees("Main needs to sign in again") && w.sees("RuneLite stopped"));

    let mut advice = |change: &dyn Fn(&mut Preferences), text: &str| {
        w.harness.state_mut().message = None;
        change(&mut w.harness.state_mut().prefs);
        w.tell([game(3), failed(3)]);
        assert!(w.sees(text), "{text}");
    };
    let command = |client: Client| {
        move |prefs: &mut Preferences| {
            let commands = [(client, "run %command%".into())];
            prefs.launch_commands = commands.into();
        }
    };
    advice(
        &command(Client::RuneScape),
        "Lone Pine, right after the start.",
    );
    advice(
        &command(Client::RuneLite),
        "Check its launch command in Settings",
    );
    if crate::platform::CHOOSES_RUNELITE {
        return;
    }
    advice(
        &|prefs| {
            prefs.launch_commands.clear();
            prefs.runelite_jar = Some("my.jar".into());
        },
        "Check your own RuneLite jar in Settings",
    );
}

#[test]
fn choices_that_are_still_there_are_not_overwritten() {
    let web = FakeWeb::default();
    let mut w = Window::finding(web.clone(), web, SIZE, b"{");
    let path = w.dir.path().join("window.json");
    std::fs::rename(w.dir.path().join("window.json.bad"), &path).unwrap();
    w.harness.state_mut().take_lost(Lost::StillThere);
    w.harness.run_steps(3);
    assert!(w.sees("restart Lodestone") && w.sees("isn’t saved"));
    w.click("Quick launch");
    w.harness.state().saver.finish(Duration::from_secs(20));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn the_stone_hangs_in_both_views_with_no_line_below() {
    let at = super::top_bar::HEIGHT;
    let drawn = |w: &Window| {
        let shapes = w.harness.output().shapes.iter().map(|s| &s.shape);
        let shapes: Vec<_> = shapes.collect();
        let middle = w.harness.ctx.content_rect().center().x;
        // The frame around the stone has six corners.
        let stone = shapes.iter().any(|shape| {
            matches!(shape, Shape::Path(p) if p.points.len() == 6
                && (p.visual_bounding_rect().center().x - middle).abs() < 1.0)
        });
        let line = shapes.iter().any(|shape| {
            matches!(shape, Shape::LineSegment { points: [a, b], .. }
                if a.y == b.y && b.x - a.x > 600.0 && (at..at + 9.0).contains(&a.y))
        });
        (stone, line)
    };
    let mut w = Window::new().with_accounts();
    assert_eq!(drawn(&w), (true, false));
    w.click("Quick launch");
    assert_eq!(drawn(&w), (true, false));
    // Also in the small window that it opens with.
    assert_eq!(drawn(&simple(FakeWeb::default())), (true, false));
}

#[test]
fn silent_servers_are_soon_asked_less_often() {
    let web = FakeWeb::default();
    let mut w = simple(web.clone());
    // Only now, as how often it asks while it opens depends on the computer.
    *web.silent.lock().unwrap() = vec![""];
    // From the first of these on, time only goes by here.
    let mut wait = |seconds: f64| {
        let asked = |w: &Window| w.harness.state().servers_asked_at[&Game::OldSchool];
        let before = asked(&w);
        let time = w.harness.ctx.input(|i| i.time);
        w.harness.input_mut().time = Some(time + seconds);
        w.harness.run_steps(1);
        w.settle();
        asked(&w) > before
    };
    assert!(wait(121.0));
    let asked = [31.0; 6].map(&mut wait);
    assert_eq!(asked, [true, true, true, false, false, false]);
    assert!(wait(31.0));
}

#[test]
fn only_pictures_of_the_news_that_is_shown_are_kept() {
    let mut w = Window::new();
    let ctx = w.harness.ctx.clone();
    let url = |name: &str| Url::parse(&format!("https://example.com/{name}.jpg")).unwrap();
    let app = w.harness.state_mut();
    for name in ["old", "new"] {
        let picture = ctx.load_texture(
            name,
            eframe::egui::ColorImage::example(),
            Default::default(),
        );
        app.pictures.insert(url(name), Picture::Ready(picture));
    }
    let post = Post {
        title: "Post".into(),
        date: String::new(),
        link: url("post"),
        picture: Some(url("new")),
    };
    app.take_news(Game::OldSchool, Some(Got::News(vec![post])));
    assert!(app.pictures.contains_key(&url("new")));
    assert!(!app.pictures.contains_key(&url("old")));
}

#[test]
fn a_launch_command_is_saved_when_lodestone_ends_at_once() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Old School");
    write(&mut w, "RuneLite launch command", "run %command%");
    eframe::App::on_exit(w.harness.state_mut());
    let saved = w.preferences().launch_commands;
    assert_eq!(saved[&Client::RuneLite], "run %command%");
}

#[test]
fn a_chosen_character_that_is_hidden_comes_back_as_chosen() {
    let mut w = Window::new().with_accounts();
    w.click("Character: Stonecutter, Main#1234");
    w.click("Lone Pine");
    for field in [
        "Character: Stonecutter, Main#1234",
        "Character: Lone Pine, Ironman#5678",
    ] {
        open_settings(&mut w, "Characters");
        w.click("Show Lone Pine");
        w.press(Key::Escape);
        assert!(w.sees(field), "{field}");
    }
}

#[test]
fn with_everything_hidden_the_way_back_is_clear() {
    let mut all = accounts();
    all.truncate(1);
    let mut w = Window::new();
    w.tell([Event::AccountsChanged(all), Event::Idle]);
    open_settings(&mut w, "Characters");
    w.click("Show Stonecutter");
    w.click("Show Copperling");
    w.press(Key::Escape);
    w.click("Play");
    assert!(w.commands.try_recv().is_err());
    w.click("Character: All characters are hidden, Choose them in Settings");
    w.click("Choose characters");
    w.click("Show Copperling");
    w.press(Key::Escape);
    assert!(w.sees("Character: Copperling, Main#1234"));
    open_settings(&mut w, "Characters");
    w.click("Show Copperling");
    w.press(Key::Escape);
    w.click("Quick launch");
    assert!(w.sees("All characters are hidden"));
    w.click("Choose characters");
    assert!(w.sees("Show Copperling"));
}

#[test]
fn accounts_are_moved_in_the_settings() {
    let mut w = simple(FakeWeb::default());
    // Nothing to move by accident in the views.
    assert!(all_grips(&w).is_empty());
    // Also while a game starts.
    w.click("Play RuneLite as Stonecutter");
    open_settings(&mut w, "Characters");
    let first = [
        "Move Main#1234, 1 of 3",
        "Move Ironman#5678, 2 of 3",
        "Move Old one#9012, 3 of 3",
    ];
    assert_eq!(grips(&w), first);
    drag(&mut w, first[0], first[1], |w| w.press(Key::Escape));
    assert!(w.preferences().account_order.is_empty());
    if !w.sees(first[0]) {
        open_settings(&mut w, "Characters");
    }
    drag(&mut w, first[0], first[1], |_| {});
    let moved = [
        "Move Ironman#5678, 1 of 3",
        "Move Main#1234, 2 of 3",
        "Move Old one#9012, 3 of 3",
    ];
    assert_eq!(grips(&w), moved);
    assert_eq!(w.preferences().account_order, ["b", "a", "c"]);

    // The worker's own order doesn't undo it.
    w.tell([Event::AccountsChanged(accounts()), Event::Idle]);
    assert_eq!(grips(&w), moved);
    w.press(Key::Escape);
    let shown = [
        "Ironman#5678",
        "Lone Pine",
        "Main#1234",
        "Stonecutter",
        "Copperling",
        "Old one#9012",
    ];
    assert_eq!(in_simple_view(&w), shown);

    // A removed account isn't remembered, and a single one has no grip.
    let only = vec![accounts().remove(1)];
    w.tell([Event::AccountsChanged(only)]);
    assert_eq!(w.preferences().account_order, ["b"]);
    open_settings(&mut w, "Characters");
    assert!(all_grips(&w).is_empty());
}

#[test]
fn characters_are_moved_in_the_settings() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Characters");
    // An account with a single character has nothing to move.
    let first = ["Move Stonecutter, 1 of 2", "Move Copperling, 2 of 2"];
    assert_eq!(character_grips(&w), first);
    // Far past the last one it stays in its own account. A hidden one moves too.
    w.click("Show Copperling");
    drag(&mut w, first[0], "Move Old one#9012, 3 of 3", |_| {});
    let moved = ["Move Copperling, 1 of 2", "Move Stonecutter, 2 of 2"];
    assert_eq!(character_grips(&w), moved);
    assert_eq!(grips(&w)[0], "Move Main#1234, 1 of 3");
    let order = |w: &Window| w.preferences().character_order;
    assert_eq!(order(&w)["a"], ["a-Copperling", "a-Stonecutter"]);

    // The worker's own order doesn't undo it, and a new one comes last, shown.
    let mut more = accounts();
    more[0].characters.insert(
        0,
        Character {
            account_id: "a-Willow Bend".into(),
            display_name: "Willow Bend".into(),
        },
    );
    w.tell([Event::AccountsChanged(more), Event::Idle]);
    let three = [
        "Move Copperling, 1 of 3",
        "Move Stonecutter, 2 of 3",
        "Move Willow Bend, 3 of 3",
    ];
    assert_eq!(character_grips(&w), three);
    w.press(Key::Escape);
    w.click("Character: Stonecutter, Main#1234");
    assert!(w.sees("Willow Bend") && !w.sees("Copperling"));
    assert!(all_grips(&w).is_empty());

    let mut fewer = accounts();
    fewer.remove(0);
    w.tell([Event::AccountsChanged(fewer)]);
    assert!(order(&w).is_empty());
}

#[test]
fn moving_does_not_change_who_plays() {
    // Nobody was chosen yet, so Play starts the first one.
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Characters");
    w.click("Move Stonecutter, 1 of 2");
    w.press(Key::ArrowDown);
    assert_eq!(character_grips(&w)[1], "Move Stonecutter, 2 of 2");
    w.click("Move Main#1234, 1 of 3");
    w.press(Key::ArrowUp);
    assert_eq!(grips(&w)[0], "Move Main#1234, 1 of 3");
    // Stays on the same account, so more presses move it further.
    w.press(Key::ArrowDown);
    w.press(Key::ArrowDown);
    assert_eq!(grips(&w)[2], "Move Main#1234, 3 of 3");
    w.press(Key::ArrowUp);
    assert_eq!(w.preferences().account_order, ["b", "a", "c"]);
    w.press(Key::Escape);
    assert!(w.sees("Character: Stonecutter, Main#1234"));
    w.click("RuneScape");
    assert!(w.sees("Character: Stonecutter, Main#1234"));
}

#[test]
fn a_press_moves_a_button_of_quick_launch_one_place() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Quick launch");
    // Jagex's own client for Old School isn't there on Linux.
    let before = all_grips(&w);
    let count = before.len();
    assert!(count >= 3);
    let first_two = |w: &Window| all_grips(w)[..2].to_vec();
    w.click(&format!("Move RuneLite, 1 of {count}"));
    w.press(Key::ArrowDown);
    let moved = ["HDOS, 1", "RuneLite, 2"].map(|one| format!("Move {one} of {count}"));
    assert_eq!(first_two(&w), moved);
    w.press(Key::ArrowUp);
    assert_eq!(all_grips(&w), before);
}

#[test]
fn arrow_keys_walk_past_the_grips_and_move_nothing() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Characters");
    let before = all_grips(&w);
    assert_eq!(before.len(), 5);
    for from in ["Show Stonecutter", "Show Lone Pine"] {
        w.harness.get_by_label(from).focus();
        w.harness.run_steps(2);
        for key in [Key::ArrowDown, Key::ArrowUp] {
            for _ in 0..6 {
                w.press(key);
                assert_eq!(all_grips(&w), before, "from {from}");
            }
        }
    }
}

#[test]
fn all_buttons_of_the_simple_view_end_at_the_same_line() {
    let mut w = simple(FakeWeb::default());
    let mut all = accounts();
    for characters in [2, 1] {
        all[0].characters.truncate(characters);
        w.tell([Event::AccountsChanged(all.clone()), Event::Idle]);
        let ends = [
            "Play RuneScape as Stonecutter",
            "Play RuneScape as Lone Pine",
            "Sign in to Old one#9012 again",
            "Play Dragonwilds on Steam",
        ]
        .map(|name| w.harness.get_by_label(name).rect().right());
        assert!(ends.iter().all(|end| *end == ends[0]), "{ends:?}");
    }
}

#[test]
fn the_simple_view_shows_who_plays_and_who_must_sign_in() {
    let mut w = simple(FakeWeb::default());
    w.tell([Event::GameStarted {
        character_id: "b-Lone Pine".into(),
        id: 1,
        character: "Lone Pine".into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    }]);
    assert!(w.sees("Lone Pine, RuneLite running"));
    w.tell([closed(1)]);
    assert!(!w.sees("running"));
    assert!(!w.sees("Rusty Nail"));
    w.click("Sign in to Old one#9012 again");
    let again = Command::ReSignIn { sub: "c".into() };
    assert_eq!(w.commands.try_recv(), Ok(again));
    // Nothing starts in the middle of that.
    let play = w.harness.get_by_label("Play RuneLite as Stonecutter");
    assert!(play.accesskit_node().is_disabled());
    w.click("Play Dragonwilds on Steam");
    assert_eq!(w.opened(1), ["steam://rungameid/1374490"]);
}

#[test]
fn an_account_without_characters_cannot_play() {
    let mut w = Window::new();
    let mut account = accounts().remove(0);
    account.characters.clear();
    w.tell([Event::AccountsChanged(vec![account]), Event::Idle]);
    let play = w.harness.get_by_label("Play");
    assert!(play.accesskit_node().is_disabled());
    assert!(w.sees("Character: No characters yet, Main#1234"));
}

#[test]
fn starting_shows_on_the_button_and_once() {
    let mut w = Window::new().with_accounts();
    w.click("Play");
    w.tell([Event::Busy("Preparing…".into())]);
    assert!(
        w.harness
            .get_by_label("Starting…")
            .accesskit_node()
            .is_disabled()
    );
    w.tell([Event::Progress(0.62)]);
    assert!(w.harness.query_by_label("Downloading 62%").is_some());
    // Elsewhere nothing starts, but nothing is said to be downloading either.
    w.click("RuneScape");
    let play = w.harness.get_by_label("Play");
    assert!(play.accesskit_node().is_disabled());
    let _ = w.commands.try_recv();
    w.click("Play");
    assert!(w.commands.try_recv().is_err());
    // Steam doesn't need Lodestone's worker.
    w.click("Dragonwilds");
    w.click("Play on Steam");
    assert_eq!(w.opened(1), ["steam://rungameid/1374490"]);
}

#[test]
fn running_games_are_listed_until_they_close() {
    let mut w = Window::new().with_accounts();
    let started = |id, character: &str| Event::GameStarted {
        character_id: character.into(),
        id,
        character: character.into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    };
    w.tell([started(1, "Stonecutter"), started(2, "Lone Pine")]);
    assert!(w.sees("Stonecutter, RuneLite") && w.sees("Lone Pine, RuneLite"));
    w.tell([closed(1)]);
    assert!(!w.sees("Stonecutter, RuneLite") && w.sees("Lone Pine, RuneLite"));
    w.tell([closed(2)]);
    assert!(!w.sees("Running now"));
}

#[test]
fn a_click_on_a_running_game_brings_it_to_the_front() {
    let asked = Arc::new(Mutex::new(vec![]));
    let started = |id: u64, client: &'static str, has_window: bool| {
        let asked = asked.clone();
        Event::GameStarted {
            character_id: "a-Stonecutter".into(),
            id,
            character: "Stonecutter".into(),
            client,
            front: Some(Front::new(move || {
                asked.lock().unwrap().push(client);
                has_window
            })),
            stop: Stop::new(|| {}),
            log: None,
        }
    };
    for mut w in [
        Window::new().with_accounts(),
        simple(FakeWeb::default()).with_accounts(),
    ] {
        w.tell([started(1, "RuneLite", true), started(2, "RuneScape", false)]);
        w.click("Show RuneScape as Stonecutter");
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), ["RuneScape"]);
        assert!(w.sees("RuneScape has no window yet"));
        w.click("Show RuneLite as Stonecutter");
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), ["RuneLite"]);
        // Clicking never starts another one.
        assert!(w.commands.try_recv().is_err());
        w.tell([closed(2)]);
        assert!(!w.sees("Show RuneScape") && w.sees("Show RuneLite"));
    }
}

#[test]
fn news_opens_in_the_browser_and_can_be_retried() {
    let web = FakeWeb::default();
    *web.offline.lock().unwrap() = true;
    let mut w = Window::with(web.clone(), web, SIZE);
    assert!(w.sees("News couldn’t be loaded"));
    *w.web.offline.lock().unwrap() = false;
    w.click("Try loading the news again");
    w.settle();
    w.click("Post 1, 1 December 2026");
    w.click("View all news in your browser");
    let all = Game::OldSchool.all_news();
    let opened = w.opened(2);
    assert!(opened.contains(&"https://example.com/1".to_owned()));
    assert!(opened.contains(&all.to_owned()));
}

#[test]
fn a_maintenance_notice_is_on_its_own_tab_and_can_be_switched_off() {
    let web = FakeWeb::default();
    *web.notice.lock().unwrap() =
        r#"{"playDisabled":true,"psaEnabled":true,"psaMessage":"Back at noon."}"#.into();
    let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
    assert!(w.sees("Old School: Back at noon."));
    // The notice may be wrong or late, so playing stays possible.
    w.click("Play anyway");
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
    w.tell([Event::Idle]);
    w.click("RuneScape");
    assert!(!w.sees("Back at noon."));
    // All games are in Quick launch.
    w.click("Quick launch");
    assert!(w.sees("Old School: Back at noon."));
    w.click("Home");
    w.click("Old School");
    assert!(w.sees("Old School: Back at noon."));
    open_settings(&mut w, "General");
    w.scroll_and_click("Show maintenance notices");
    assert!(!w.sees("Back at noon."));
    assert!(!w.preferences().show_notices);
}

#[test]
fn the_simple_view_shows_the_notices_of_the_chosen_games() {
    let web = FakeWeb::default();
    *web.notice.lock().unwrap() = r#"{"psaEnabled":true,"psaMessage":"Back at noon."}"#.into();
    let mut w = simple(web);
    let notice = "Old School: Back at noon.";
    assert!(w.sees(notice));
    open_settings(&mut w, "Quick launch");
    w.scroll_and_click("RuneScape notices");
    w.press(Key::Escape);
    assert!(w.sees(notice));
    open_settings(&mut w, "Quick launch");
    w.scroll_and_click("Old School notices");
    w.press(Key::Escape);
    assert!(!w.sees(notice));
    let prefs = w.preferences();
    assert!(!prefs.not_in_simple_view.is_empty());
    // On its own tab it stays, also after a restart.
    w.click("Home");
    assert!(w.sees(notice));
    w.click("Quick launch");
    assert!(!w.sees(notice));
    let w = Window::remembering(w.web.clone(), w.web.clone(), SIMPLE_SIZE, &prefs);
    assert!(!w.sees(notice));

    // Without any notices there is nothing to choose.
    let mut w = Window::new();
    open_settings(&mut w, "Quick launch");
    assert!(w.sees("Old School notices"));
    w.press(Key::Escape);
    open_settings(&mut w, "General");
    w.scroll_and_click("Show maintenance notices");
    w.press(Key::Escape);
    open_settings(&mut w, "Quick launch");
    assert!(!w.sees("Old School notices") && w.sees("Switched off under General"));
}

/// The buttons of a character in Quick launch, from left to right.
fn buttons(w: &Window) -> Vec<String> {
    let mut all: Vec<_> = w
        .harness
        .query_all_by_label_contains(" as Stonecutter")
        .map(|n| (n.rect().left(), n.accesskit_node().label().unwrap()))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let name = |text: String| {
        let text = text.strip_prefix("Play ").unwrap_or(&text);
        text.trim_end_matches(" as Stonecutter").to_owned()
    };
    all.into_iter().map(|(_, text)| name(text)).collect()
}

const OFFICIAL: &str = "Old School official client";

#[test]
fn the_buttons_of_the_simple_view_can_be_chosen_and_moved() {
    let mut w = simple(FakeWeb::default());
    assert_eq!(buttons(&w), ["RuneLite", "RuneScape"]);
    assert!(w.sees("Old School servers") && w.sees("RuneScape servers"));
    let has_official = crate::platform::OLD_SCHOOL.is_some();
    open_settings(&mut w, "Quick launch");
    assert_eq!(w.sees(OFFICIAL), has_official);
    assert!(w.sees("Example: RuneLite, RuneScape"));

    // Only one game: nothing about the other one either.
    w.click("RuneLite");
    assert!(w.sees("Example: RuneScape"));
    w.press(Key::Escape);
    assert_eq!(buttons(&w), ["RuneScape"]);
    assert!(!w.sees("Old School servers") && w.sees("RuneScape servers"));

    open_settings(&mut w, "Quick launch");
    w.click("RuneLite");
    if has_official {
        w.click(OFFICIAL);
        w.press(Key::Escape);
        assert_eq!(buttons(&w), ["RuneLite", "Old School", "RuneScape"]);
        // Each starts its own client.
        w.click("Play Old School as Stonecutter");
        assert!(matches!(
            w.commands.try_recv(),
            Ok(Command::LaunchOldSchool { .. })
        ));
        w.click("Play RuneLite as Stonecutter");
        w.tell([Event::Idle]);
        assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
        w.tell([Event::Idle]);
        open_settings(&mut w, "Quick launch");
    }
    let count = if has_official { 4 } else { 3 };
    let last = format!("Move RuneScape, {count} of {count}");
    let first = format!("Move RuneLite, 1 of {count}");
    drag(&mut w, &last, &first, |_| {});
    w.press(Key::Escape);
    assert_eq!(buttons(&w)[..2], ["RuneScape", "RuneLite"]);

    // It is the same after a restart, and Home has its own choice.
    let prefs = w.preferences();
    let mut w = Window::remembering(w.web.clone(), w.web.clone(), SIMPLE_SIZE, &prefs);
    w = w.with_accounts();
    assert_eq!(buttons(&w)[..2], ["RuneScape", "RuneLite"]);
    w.click("Home");
    w.click("Play");
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
}

#[test]
fn dragonwilds_can_be_left_out_of_the_simple_view() {
    let mut w = simple(FakeWeb::default());
    assert!(w.sees("Play Dragonwilds on Steam"));
    open_settings(&mut w, "Quick launch");
    w.scroll_and_click("Show Dragonwilds");
    w.press(Key::Escape);
    assert!(!w.sees("Play Dragonwilds on Steam"));
    assert!(!w.preferences().show_dragonwilds);
    w.click("Home");
    w.click("Dragonwilds");
    assert!(w.sees("Play on Steam"));
}

#[test]
fn the_light_shows_whether_the_servers_work() {
    let web = FakeWeb::default();
    let open = |silent: &[&'static str]| {
        *web.silent.lock().unwrap() = silent.to_vec();
        Window::with(web.clone(), web.clone(), SIZE).with_accounts()
    };
    let online = "Old School servers: Online, 108,472 playing";
    let mut w = open(&[]);
    assert!(w.sees(online));
    assert!(!w.sees("RuneScape servers"));
    w.click("RuneScape");
    w.settle();
    let runescape = "RuneScape servers: Online, 23,310 playing";
    assert!(w.sees(runescape));
    w.click("Dragonwilds");
    assert!(!w.sees("servers:"));
    w.click("Quick launch");
    assert!(w.sees(online) && w.sees(runescape));

    let mut w = open(&["oldschool"]);
    assert!(w.sees("Old School servers: Offline"));
    // It may be wrong, so playing stays possible.
    w.click("Play anyway");
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));

    assert!(open(&[""]).sees("Old School servers: Couldn’t check"));

    *web.notice.lock().unwrap() =
        r#"{"psaEnabled":true,"psaMessage":"Reboot today at 11:30 UTC."}"#.into();
    *web.written.lock().unwrap() = Some("Wed, 23 Dec 2099 10:00:58 GMT".into());
    assert!(open(&[]).sees("Old School servers: Update announced"));
    *web.written.lock().unwrap() = Some("Wed, 23 Dec 2020 10:00:58 GMT".into());
    assert!(open(&[]).sees(online));
    *web.notice.lock().unwrap() = r#"{"playDisabled":true,"psaEnabled":false}"#.into();
    assert!(open(&[]).sees("Old School servers: Offline"));
}

#[test]
fn after_a_restart_the_light_is_green_and_the_notice_gone() {
    let web = FakeWeb::default();
    let now = SystemTime::now();
    let written = httpdate::fmt_http_date(now);
    // "Wed, 23 Dec 2026 10:00:58 GMT"
    let time = &written[17..22];
    *web.notice.lock().unwrap() =
        format!(r#"{{"psaEnabled":true,"psaMessage":"Reboot today at {time} UTC."}}"#);
    *web.written.lock().unwrap() = Some(written.clone());
    let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
    let ask_again = |w: &mut Window| {
        w.harness.state_mut().servers_asked_at.clear();
        w.settle();
    };
    ask_again(&mut w);
    assert!(w.sees("Update announced") && w.sees("Reboot today"));
    *w.web.silent.lock().unwrap() = vec!["oldschool"];
    ask_again(&mut w);
    assert!(w.sees("Old School servers: Offline") && w.sees("Reboot today"));
    w.web.silent.lock().unwrap().clear();
    ask_again(&mut w);
    assert!(w.sees("Old School servers: Online") && !w.sees("Reboot today"));
}

/// A page, or a part of the page Makeover Mage.
fn open_settings(w: &mut Window, page: &str) {
    let parts = ["Theme", "Banner", "Background", "Play button"];
    if parts.contains(&page) {
        open_settings(w, "Makeover Mage");
        w.click(&format!("Change: {page}"));
        w.settle();
        return;
    }
    w.click("Settings");
    w.harness.get_all_by_label(page).last().unwrap().click();
    w.harness.run_steps(4);
}

/// The texts that end in dots because they didn't fit.
fn cut_off(w: &Window) -> Vec<String> {
    fn look(shape: &Shape, cut: &mut Vec<String>) {
        match shape {
            Shape::Vec(all) => all.iter().for_each(|shape| look(shape, cut)),
            Shape::Text(text) if text.galley.elided => cut.push(text.galley.text().into()),
            _ => {}
        }
    }
    let mut cut = vec![];
    for shape in &w.harness.output().shapes {
        look(&shape.shape, &mut cut);
    }
    cut
}

#[test]
fn nothing_beside_the_news_is_cut_off() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIZE, vec2(720.0, 560.0)] {
            let prefs = Preferences {
                theme,
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs);
            w.tell([Event::AccountsChanged(vec![]), Event::Idle]);
            assert!(w.sees("Sign in to Jagex"));
            let check = |w: &Window, when: &str| {
                let cut = cut_off(w);
                assert!(cut.is_empty(), "{theme:?}, {size}, {when}: {cut:?}");
            };
            check(&w, "without an account");
            w = w.with_accounts();
            let all = accounts().into_iter().map(|account| {
                let ids = account.characters.into_iter().map(|c| c.account_id);
                (account.sub, ids.collect())
            });
            let all = all.collect();
            w.harness.state_mut().prefs.hidden_characters = all;
            w.harness.run_steps(3);
            assert!(w.sees("All characters are hidden"));
            check(&w, "all hidden");
            w.harness.state_mut().prefs.hidden_characters.clear();
            w.harness.run_steps(3);
            check(&w, "with accounts");
            w.click("Dragonwilds");
            check(&w, "Dragonwilds");
            w.click("Old School");
            w.click("Play");
            check(&w, "starting");
            for done in [0.05, 0.62, 1.0] {
                w.tell([Event::Progress(done)]);
                check(&w, "downloading");
            }
        }
    }
}

#[test]
fn shadows_fade_with_their_text() {
    use eframe::egui::{Align2, Context, FontId, RawInput};
    let shadows = |color: Color32| {
        let ctx = Context::default();
        theme::apply(&ctx, Theme::RuneScape);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            let font = FontId::proportional(16.0);
            ui.painter()
                .text(Default::default(), Align2::LEFT_TOP, "Play", font, color);
            surface::shadows(ui.ctx());
        });
        output.textures_delta.clear();
        let mut found = vec![];
        for clipped in output.shapes {
            if let Shape::Vec(both) = clipped.shape {
                for shape in both {
                    if let Shape::Text(text) = shape {
                        found.extend(text.override_text_color);
                    }
                }
            }
        }
        found
    };
    assert_eq!(shadows(Color32::WHITE), [Color32::BLACK]);
    let faded = Color32::from_white_alpha(100);
    assert_eq!(shadows(faded), [Color32::from_black_alpha(100)]);
}

#[test]
fn names_in_the_simple_view_are_never_cut_off() {
    // At most 12 characters, by Jagex's rules.
    for names in [
        ["Swamp Walker", "Twelveletter"],
        ["WWWWWWWWWWWW", "MMMMMMMMMMMM"],
    ] {
        for width in [SIMPLE_SIZE.x, 650.0] {
            let prefs = Preferences {
                simple_view: true,
                buttons: Some(Client::ALL.into()),
                ..Default::default()
            };
            let web = FakeWeb::default();
            let size = vec2(width, SIMPLE_SIZE.y);
            let mut w = Window::remembering(web.clone(), web, size, &prefs);
            let mut all = accounts();
            for (character, name) in all[0].characters.iter_mut().zip(names) {
                character.display_name = name.into();
            }
            w.tell([Event::AccountsChanged(all), Event::Idle]);
            assert!(cut_off(&w).is_empty(), "{width}: {:?}", cut_off(&w));
            // Also while something starts.
            w.click(&format!("Play RuneLite as {}", names[0]));
            w.click(&format!("Play HDOS as {}", names[1]));
            assert!(cut_off(&w).is_empty(), "{width}: {:?}", cut_off(&w));
            // All buttons are as wide, also for the other accounts.
            let wide = |name: &str| w.harness.get_by_label(name).rect().width();
            let first = wide(&format!("Play RuneScape as {}", names[0]));
            assert!((first - wide("Play RuneScape as Lone Pine")).abs() < 0.1);
        }
    }
    // Where there is room, they stay as they were.
    let w = simple(FakeWeb::default());
    let button = w.harness.get_by_label("Play RuneLite as Stonecutter");
    assert_eq!(button.rect().width(), 120.0);
}

#[test]
fn nothing_in_the_settings_is_cut_off() {
    let small = vec2(720.0, 560.0);
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for (size, simple_view) in [(SIZE, false), (small, false), (small, true)] {
            let prefs = Preferences {
                theme,
                simple_view,
                buttons: Some(Client::ALL.into()),
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
            *w.startup.0.lock().unwrap() = true;
            let before = cut_off(&w);
            for page in [
                "Theme",
                "Banner",
                "Background",
                "Play button",
                "General",
                "Characters",
                "Quick launch",
                "Startup and closing",
                "Graphics",
                "Old School",
                "RuneScape",
                "Dragonwilds",
                "About",
            ] {
                open_settings(&mut w, page);
                if page == "Play button" && theme == Theme::RuneScape {
                    w.click("Play button: Wears with use");
                }
                let mut cut = cut_off(&w);
                cut.retain(|text| !before.contains(text));
                assert!(cut.is_empty(), "{theme:?}, {size}, {page}: {cut:?}");
                w.press(Key::Escape);
            }
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn runelite_on_a_mac_is_the_official_one_or_an_own_choice() {
    let settings =
        |app: Option<&str>, found: Option<&str>, version: Option<&str>| Event::SettingsChanged {
            runelite_app: app.map(Into::into),
            runelite_found: found.map(Into::into),
            runelite_version: version.map(Into::into),
            rs3_version: None,
            old_school_version: None,
        };
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Old School");
    assert!(w.sees("Not installed yet. The first start downloads it."));
    assert!(w.sees("Choose RuneLite.app") && !w.sees("Use the official RuneLite"));
    let original = "/x/runelite/original/RuneLite.app";
    w.tell([settings(None, Some(original), Some("2.8.1"))]);
    assert!(w.sees("Official version 2.8.1, with a Dock icon for each character"));
    assert!(!w.sees(original) && !w.sees("Use the official RuneLite"));

    let own = "/Applications/Mine.app";
    w.tell([settings(Some(own), Some(own), Some("2.8.1"))]);
    assert!(w.sees("Using /Applications/Mine.app. Clients can share one Dock icon"));
    w.tell([settings(Some(own), None, None)]);
    assert!(w.sees("The RuneLite.app you chose isn’t there."));
    assert!(w.sees("Choose RuneLite.app"));
    w.click("Use the official RuneLite");
    let official = Command::SetRuneLiteApp { path: None };
    assert_eq!(w.commands.try_recv(), Ok(official));
}

fn write(w: &mut Window, field: &str, text: &str) {
    w.harness.get_by_label(field).focus();
    w.harness.run_steps(2);
    w.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    w.harness.run_steps(2);
    w.harness.get_by_label(field).type_text(text);
    w.harness.run_steps(4);
}

#[test]
fn all_accounts_share_runelites_folder_and_options() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Old School");
    assert!(w.sees(".runelite, for all accounts."));
    let home = std::env::home_dir().unwrap();
    assert_eq!(w.sees(&home.display().to_string()), cfg!(windows));
    assert!(!w.sees("Change folder"));
    w.click("Configure RuneLite");
    assert_eq!(w.commands.try_recv(), Ok(Command::ConfigureRuneLite));
}

#[test]
fn a_launch_command_is_saved_and_used() {
    let field = "RuneLite launch command";
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Old School");
    write(&mut w, field, " run --fast %command% ");
    // Leaving the page is enough, and so is Escape.
    w.press(Key::Escape);
    let saved = |w: &Window| w.preferences().launch_commands;
    let run = "run --fast %command%";
    assert_eq!(saved(&w), [(Client::RuneLite, run.to_owned())].into());
    w.click("Play");
    let with = |text: &str| Command::LaunchRuneLite {
        sub: "a".into(),
        character_id: "a-Stonecutter".into(),
        jar: None,
        wrapper: Wrapper::parse(text).unwrap(),
    };
    assert_eq!(w.commands.try_recv(), Ok(with(run)));
    w.tell([Event::Idle]);

    // A mistake is shown, stays to be fixed, and changes nothing yet.
    open_settings(&mut w, "Old School");
    write(&mut w, field, "run");
    assert!(!w.sees("Not saved"), "not while still writing");
    w.press(Key::Tab);
    assert!(w.sees("Not saved. Add %command% where the game must start"));
    w.press(Key::Escape);
    assert!(w.sees("A launch command isn’t saved"));
    assert_eq!(saved(&w)[&Client::RuneLite], run);
    open_settings(&mut w, "Old School");
    assert!(w.sees("Not saved. Add %command%"));
    write(&mut w, field, "run %command%");
    assert!(!w.sees("Not saved"));
    w.press(Key::Tab);
    assert_eq!(saved(&w)[&Client::RuneLite], "run %command%");

    // Nothing in it means the game itself.
    w.harness.get_by_label(field).focus();
    w.harness.run_steps(2);
    w.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    w.press(Key::Backspace);
    w.press(Key::Tab);
    assert!(saved(&w).is_empty());
}

#[test]
fn a_launch_command_is_saved_when_the_window_closes() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Old School");
    write(&mut w, "RuneLite launch command", "run %command%");
    let input = w.harness.input_mut();
    let window = input.viewports.entry(ViewportId::ROOT).or_default();
    window.events = vec![ViewportEvent::Close];
    w.harness.step();
    let saved = w.preferences().launch_commands;
    assert_eq!(saved, [(Client::RuneLite, "run %command%".into())].into());
}

#[test]
fn a_preview_that_failed_is_tried_again() {
    let web = FakeWeb::default();
    *web.offline.lock().unwrap() = true;
    let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
    let failed = |w: &Window| {
        let previews = w.harness.state().previews.values();
        previews.filter(|p| matches!(p, Picture::Failed)).count()
    };
    open_settings(&mut w, "Background");
    w.settle();
    assert_eq!(failed(&w), 2, "both official ones");
    w.press(Key::Escape);
    assert_eq!(failed(&w), 0);
}

#[test]
fn the_keyboard_skips_news_that_is_still_loading() {
    let mut w = Window::new().with_accounts();
    let news = &mut w.harness.state_mut().news;
    news.get_mut(&Game::OldSchool).unwrap().feed = Feed::Loading;
    for _ in 0..30 {
        w.press(Key::Tab);
        let focused = w.harness.ctx.memory(|m| m.focused());
        let place = focused.and_then(|id| w.harness.ctx.read_response(id));
        // The cards are the largest things that can be clicked.
        assert!(place.is_none_or(|r| r.rect.height() < 150.0), "{focused:?}");
    }
}

#[test]
fn a_damaged_launch_command_starts_nothing() {
    let mut w = Window::new().with_accounts();
    let commands = &mut w.harness.state_mut().prefs.launch_commands;
    commands.insert(Client::RuneLite, "run".into());
    w.click("Play");
    assert!(w.sees("The launch command in Settings can’t be used"));
    assert!(w.commands.try_recv().is_err());
    w.click("RuneScape");
    w.click("Play");
    assert!(w.commands.try_recv().is_ok());
}

#[test]
fn hdos_can_be_chosen() {
    let mut w = Window::new().with_accounts();
    w.click("Game client: HDOS");
    assert_eq!(w.preferences().old_school_client, Client::Hdos);
    open_settings(&mut w, "Old School");
    assert!(is_chosen(&w, "Game client: HDOS"));
    write(&mut w, "HDOS launch command", "run %command%");
    w.press(Key::Escape);
    w.click("Play");
    let command = Command::LaunchHdos {
        sub: "a".into(),
        character_id: "a-Stonecutter".into(),
        wrapper: Wrapper::parse("run %command%").unwrap(),
    };
    assert_eq!(w.commands.try_recv(), Ok(command));
    w.tell([Event::Idle]);
    w.click("Quick launch");
    assert!(w.sees("Play HDOS as Stonecutter"));
}

#[test]
#[cfg(not(target_os = "linux"))]
fn the_official_old_school_client_can_be_chosen() {
    let mut w = Window::new().with_accounts();
    w.click("Game client: Official client");
    assert_eq!(w.preferences().old_school_client, Client::OldSchool);
    assert!(is_chosen(&w, "Game client: Official client"));
    assert!(!is_chosen(&w, "Game client: RuneLite"));
    let launch = |wrapper| Command::LaunchOldSchool {
        sub: "a".into(),
        character_id: "a-Stonecutter".into(),
        wrapper,
    };
    w.click("Play");
    assert_eq!(w.commands.try_recv(), Ok(launch(Wrapper::default())));
    w.tell([Event::Idle]);

    open_settings(&mut w, "Old School");
    w.click("Install the official Old School client");
    assert_eq!(w.commands.try_recv(), Ok(Command::UpdateOldSchool));
    w.tell([Event::Idle]);
    write(&mut w, "Official client launch command", "run %command%");
    w.press(Key::Escape);

    // Quick launch has no menu; it follows the settings.
    w.click("Quick launch");
    w.click("Play Old School as Stonecutter");
    let with_run = Wrapper::parse("run %command%").unwrap();
    assert_eq!(w.commands.try_recv(), Ok(launch(with_run)));
    w.tell([
        Event::GameStarted {
            character_id: "a-Stonecutter".into(),
            id: 1,
            character: "Stonecutter".into(),
            client: "Old School",
            front: None,
            stop: Stop::new(|| {}),
            log: None,
        },
        Event::Idle,
    ]);
    assert!(w.sees("Old School running"));
    open_settings(&mut w, "Old School");
    w.scroll_and_click("Game client: RuneLite");
    assert_eq!(w.preferences().old_school_client, Client::RuneLite);
    w.press(Key::Escape);
    assert!(w.sees("Play RuneLite as Stonecutter"));
    // What was started keeps its name.
    assert!(w.sees("Old School running"));
}

#[test]
#[cfg(not(target_os = "macos"))]
fn the_users_own_jar_is_used_until_they_go_back() {
    let mut w = Window::new().with_accounts();
    let jar = PathBuf::from("/built/client.jar");
    w.harness.state_mut().prefs.runelite_jar = Some(jar.clone());
    w.harness.run_steps(2);
    assert!(w.sees("Game client: Your own RuneLite"));
    w.click("Play");
    let sent = w.commands.try_recv();
    assert!(matches!(sent, Ok(Command::LaunchRuneLite { jar: Some(j), .. }) if j == jar));
    w.tell([Event::Idle]);
    open_settings(&mut w, "Old School");
    assert!(w.sees("without checking it"));
    assert!(w.sees("Your own jar starts, under Advanced"));
    w.scroll_and_click("Use the official RuneLite");
    assert_eq!(w.preferences().runelite_jar, None);
    w.press(Key::Escape);
    assert!(w.sees("Game client: RuneLite"));
}

#[test]
fn a_closed_notice_stays_closed_until_jagex_writes_another() {
    let web = FakeWeb::default();
    let say = |text: &str| {
        *web.notice.lock().unwrap() =
            format!(r#"{{"playDisabled":true,"psaEnabled":true,"psaMessage":"{text}"}}"#);
    };
    let open = |prefs: &Preferences| {
        Window::remembering(web.clone(), web.clone(), SIZE, prefs).with_accounts()
    };
    say("Back at noon.");
    let mut w = open(&Preferences::default());
    w.click("Close Old School notice");
    assert!(!w.sees("Back at noon."));
    // It's still offline, whether the notice is closed or not.
    assert!(w.sees("Play anyway"));

    let prefs = w.preferences();
    assert!(!open(&prefs).sees("Back at noon."));
    say("Back at one.");
    let w = open(&prefs);
    assert!(w.sees("Old School: Back at one."));
    // The first one may come back another week.
    say("Back at noon.");
    assert!(open(&w.preferences()).sees("Old School: Back at noon."));
}

/// Jagex uses the same words every week.
#[test]
fn a_closed_notice_comes_back_for_the_work_of_another_week() {
    let web = FakeWeb::default();
    *web.notice.lock().unwrap() =
        r#"{"psaEnabled":true,"psaMessage":"Reboot today at 11:30 UTC."}"#.into();
    let on =
        |day: u32| *web.written.lock().unwrap() = Some(format!("Wed, {day} Dec 2099 10:00:58 GMT"));
    let open = |prefs: &Preferences| {
        Window::remembering(web.clone(), web.clone(), SIZE, prefs).with_accounts()
    };
    on(16);
    let mut w = open(&Preferences::default());
    w.click("Close Old School notice");
    let prefs = w.preferences();
    assert!(!open(&prefs).sees("Reboot today"));
    on(23);
    assert!(open(&prefs).sees("Reboot today"));
}

/// The mouse draws a frame, which replaces the one that was planned.
#[test]
fn moving_the_mouse_does_not_put_off_a_check() {
    let mut w = simple(FakeWeb::default());
    w.settle();
    let now = w.harness.ctx.input(|i| i.time);
    // Every two minutes, so there is this much left.
    let left = 1.5;
    let asked = &mut w.harness.state_mut().servers_asked_at;
    asked.values_mut().for_each(|at| *at = now - 120.0 + left);
    w.harness.step();
    let output = &w.harness.output().viewport_output[&ViewportId::ROOT];
    let delay = output.repaint_delay.as_secs_f64();
    assert!(delay <= left, "{delay}");
}

#[test]
fn a_game_that_starts_leaves_a_window_in_the_tray_alone() {
    let mut w = Window::new().with_accounts();
    let prefs = &mut w.harness.state_mut().prefs;
    (prefs.minimise_on_launch, prefs.close_to_tray) = (true, true);
    w.harness.state_mut().update_tray();
    let minimises = |w: &mut Window| {
        let game = Event::GameStarted {
            character_id: "b-Lone Pine".into(),
            id: 1,
            character: "Lone Pine".into(),
            client: "RuneLite",
            front: None,
            stop: Stop::new(|| {}),
            log: None,
        };
        w.events.send(game).unwrap();
        w.harness.step();
        let output = &w.harness.output().viewport_output[&ViewportId::ROOT];
        output.commands.contains(&ViewportCommand::Minimized(true))
    };
    assert!(minimises(&mut w));
    w.after(ViewportEvent::Close);
    assert!(!minimises(&mut w));
}

#[test]
fn a_newer_lodestone_is_told_once_and_only_when_wanted() {
    let web = FakeWeb::default();
    let newest = |tag: &str| *web.newest.lock().unwrap() = Some(tag.into());
    let open = |prefs: &Preferences| {
        let mut w = Window::remembering(web.clone(), web.clone(), SIZE, prefs).with_accounts();
        w.settle();
        w
    };
    newest(concat!("v", env!("CARGO_PKG_VERSION")));
    assert!(!open(&Preferences::default()).sees("is available"));
    newest("v0.0.1");
    assert!(!open(&Preferences::default()).sees("is available"));

    newest("v99.0.0");
    let mut w = open(&Preferences::default());
    assert!(w.sees("Lodestone 99.0.0 is available"));
    w.click("Download the new Lodestone");
    assert_eq!(w.opened(1), [update::PAGE]);
    w.click("Close update notice");
    assert!(!w.sees("is available"));
    let prefs = w.preferences();
    assert!(!open(&prefs).sees("is available"), "stays closed");
    newest("v99.0.1");
    let mut w = open(&prefs);
    assert!(w.sees("Lodestone 99.0.1 is available"));

    let setting = "Tell me when there is a new version of Lodestone";
    open_settings(&mut w, "General");
    w.scroll_and_click(setting);
    assert!(!w.sees("is available"));
    let prefs = w.preferences();
    assert!(!prefs.check_for_updates);
    assert!(!open(&prefs).sees("is available"));
}

#[test]
fn a_lodestone_that_the_system_updates_doesnt_look_itself() {
    let web = FakeWeb::default();
    *web.newest.lock().unwrap() = Some("v99.0.0".into());
    let off = Preferences {
        check_for_updates: false,
        ..Default::default()
    };
    let mut w = Window::remembering(web.clone(), web, SIZE, &off).with_accounts();
    w.harness.state_mut().updated_by_system = true;
    w.harness.state_mut().prefs.check_for_updates = true;
    w.settle();
    assert!(!w.sees("is available"));
    open_settings(&mut w, "About");
    assert!(w.sees("New versions come with the updates of your other apps"));
    assert!(!w.sees("99.0.0") && !w.sees("Check now"));
    w.press(Key::Escape);
    open_settings(&mut w, "General");
    assert!(!w.sees("Tell me when there is a new version"));
}

#[test]
fn about_tells_whether_there_is_a_newer_lodestone() {
    let web = FakeWeb::default();
    let newest = |tag: Option<&str>| *web.newest.lock().unwrap() = tag.map(Into::into);
    let about = |prefs: &Preferences| {
        let mut w = Window::remembering(web.clone(), web.clone(), SIZE, prefs).with_accounts();
        w.settle();
        open_settings(&mut w, "About");
        w
    };
    // It checks for long enough to see, however soon the answer is there.
    let check = |w: &mut Window, button: &str| {
        w.click(button);
        // Time only passes with the steps here, a quarter of a second each.
        let end = Instant::now() + Duration::from_secs(10);
        let time = w.harness.ctx.input(|i| i.time);
        while w.harness.state().loader.is_waiting() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
            w.harness.input_mut().time = Some(time + 0.1);
            w.harness.step();
        }
        // Or it stands still from here.
        w.harness.input_mut().time = None;
        assert!(w.sees("Checking for a new version…"));
        assert!(!w.sees("Download opens its page") && !w.sees("newest version"));
        w.harness.run_steps(6);
        assert!(!w.sees("Checking for a new version…"));
    };
    // Also after the notice was closed.
    newest(Some("v99.0.0"));
    let mut closed = Preferences {
        closed_update: Some("99.0.0".into()),
        ..Default::default()
    };
    let mut w = about(&closed);
    assert!(w.sees("Lodestone 99.0.0 is available"));
    w.click("Download the new Lodestone");
    assert_eq!(w.opened(1), [update::PAGE]);
    w.press(Key::Escape);
    assert!(!w.sees("is available"), "stays closed in the window");

    // Switched off, it only looks when asked, and only tells it here.
    closed.check_for_updates = false;
    closed.closed_update = None;
    let mut w = about(&closed);
    assert!(w.sees("doesn’t check for new versions by itself"));
    check(&mut w, "Check for a new version now");
    assert!(w.sees("Lodestone 99.0.0 is available"));
    w.press(Key::Escape);
    assert!(!w.sees("is available"));
    open_settings(&mut w, "About");
    assert!(w.sees("doesn’t check for new versions by itself"));

    newest(None);
    let mut w = about(&Preferences::default());
    assert!(w.sees("Couldn’t check for a new version"));
    newest(Some(concat!("v", env!("CARGO_PKG_VERSION"))));
    check(&mut w, "Try again to check for a new version");
    assert!(w.sees("You have the newest version") && w.sees("Checked just now"));
    newest(Some("v99.0.0"));
    check(&mut w, "Check for a new version now");
    assert!(w.sees("Lodestone 99.0.0 is available"));
}

#[test]
fn a_notice_that_is_over_is_not_shown() {
    let web = FakeWeb::default();
    *web.notice.lock().unwrap() =
        r#"{"psaEnabled":true,"psaMessage":"Reboot today at 11:30 UTC."}"#.into();
    *web.written.lock().unwrap() = Some("Wed, 23 Dec 2020 10:00:58 GMT".into());
    let w = Window::with(web.clone(), web.clone(), SIZE);
    assert!(!w.sees("Reboot today"));
    *web.written.lock().unwrap() = Some("Wed, 23 Dec 2099 10:00:58 GMT".into());
    let w = Window::with(web.clone(), web, SIZE);
    assert!(w.sees("Reboot today"));
}

#[test]
fn account_settings_say_which_account_to_use() {
    let mut w = Window::new().with_accounts();
    w.click("Account and character settings");
    assert!(w.sees("signed in there with Main#1234"));
    assert_eq!(w.opened(1), [ACCOUNT_SETTINGS]);
}

#[test]
fn removing_an_account_is_asked_twice() {
    let mut w = Window::new().with_accounts();
    w.click("Accounts");
    w.click("Ironman#5678: Manage");
    w.click("Remove Ironman#5678…");
    assert!(w.commands.try_recv().is_err());
    w.click("Keep Ironman#5678");
    w.click("Remove Ironman#5678…");
    w.click("Remove Ironman#5678 from Lodestone");
    let remove = Command::Remove { sub: "b".into() };
    assert_eq!(w.commands.try_recv(), Ok(remove));
    assert!(!w.sees("Remove Ironman#5678 from Lodestone"), "it closes");
}

#[test]
fn settings_are_saved_and_a_background_only_when_it_loads() {
    let mut w = Window::new().with_accounts();
    w.click("Settings");
    w.click("Startup and closing");
    w.click("Minimise Lodestone when a game starts (not in Quick launch)");
    w.click("General");
    w.scroll_and_click("9 recent updates");
    w.click("Makeover Mage");
    w.click("Change: Background");
    w.click("Torchlit ruin");
    w.settle();
    let saved = w.preferences();
    assert!(saved.minimise_on_launch, "off until switched on");
    assert_eq!((saved.news_count, saved.background), (9, Background::Ruin));
    // The fake internet has no official wall.
    w.scroll_and_click("Official wall From Jagex’s site");
    w.settle();
    assert_eq!(w.preferences().background, Background::Ruin);
    assert!(w.sees("Your background hasn’t changed."));
}

#[test]
fn the_background_goes_back_to_plain() {
    let mut w = Window::new().with_accounts();
    assert_eq!(w.preferences().background, Background::Plain);
    assert_eq!(w.harness.state().wall_shown(), None);
    open_settings(&mut w, "Background");
    assert!(is_chosen(&w, "Plain"));
    // By a second click, and by choosing it.
    for back in ["Torchlit ruin", "Plain"] {
        w.click("Torchlit ruin");
        w.settle();
        assert_eq!(w.harness.state().wall_shown(), Some(Background::Ruin));
        w.click(back);
        w.settle();
        assert_eq!(w.harness.state().wall_shown(), None);
        assert_eq!(w.preferences().background, Background::Plain);
    }
    // While another one is still loading.
    w.click("Castle wall");
    w.click("Plain");
    w.settle();
    assert_eq!(w.harness.state().wall_shown(), None);
    assert_eq!(w.preferences().background, Background::Plain);
}

#[test]
fn the_theme_changes_at_once_and_moves_nothing() {
    let mut w = Window::new().with_accounts();
    let places = |w: &Window| {
        [
            "Play",
            "Character: Stonecutter, Main#1234",
            "Community website",
        ]
        .map(|name| w.harness.get_by_label(name).rect())
    };
    let before = places(&w);
    open_settings(&mut w, "Theme");
    assert!(is_chosen(&w, "Theme: RuneScape"));
    w.click("Theme: Old School");
    assert!(is_chosen(&w, "Theme: Old School"));
    assert_eq!(w.preferences().theme, Theme::OldSchool);
    assert_eq!(theme::current(), Theme::OldSchool);
    w.press(Key::Escape);
    assert_eq!(places(&w), before);
    // The next start has it too.
    let prefs = w.preferences();
    theme::apply(&w.harness.ctx, Theme::RuneScape);
    let web = FakeWeb::default();
    let _w = Window::remembering(web.clone(), web, SIZE, &prefs);
    assert_eq!(theme::current(), Theme::OldSchool);
}

/// Opened with a button that wears with use, after so many clicks.
fn wearing(clicks: u32, prefs: Preferences) -> Window {
    let prefs = Preferences {
        play_button: PlayButton {
            look: Look::WearsWithUse,
            speed: Speed::Quickly,
            renewal: Renewal::EveryWeek,
            clicks,
            since: FRIDAY,
        },
        ..prefs
    };
    let web = FakeWeb::default();
    Window::remembering(web.clone(), web, SIZE, &prefs).with_accounts()
}

/// How the worker says that a game runs.
fn game_started(id: u64) -> Event {
    Event::GameStarted {
        character_id: "b-Lone Pine".into(),
        id,
        character: "Lone Pine".into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    }
}

/// How long Lodestone rests before it draws again.
fn rest(w: &Window) -> Duration {
    w.harness.output().viewport_output[&ViewportId::ROOT].repaint_delay
}

#[test]
fn a_game_that_starts_wears_play_wherever_it_is_started() {
    let clicks = |w: &Window| w.preferences().play_button.clicks;
    let shown = |w: &Window| w.harness.state().wearing.shown;
    let mut w = wearing(0, Preferences::default());
    w.click("Play");
    // Not yet: it may still fail, for example without internet.
    assert_eq!(w.harness.state().prefs.play_button.clicks, 0);
    w.tell([Event::Error("Jagex can't be reached".into()), Event::Idle]);
    assert_eq!(w.harness.state().prefs.play_button.clicks, 0);
    w.click("Play");
    w.tell([game_started(1), Event::Idle]);
    w.harness.run_steps(40);
    assert_eq!(clicks(&w), 1);
    assert!((shown(&w) - 1.0 / 30.0).abs() < 0.001, "{}", shown(&w));
    w.click("Dragonwilds");
    w.click("Play on Steam");
    assert_eq!(clicks(&w), 2);
    w.click("Quick launch");
    w.click("Play RuneLite as Copperling");
    w.tell([game_started(2), Event::Idle]);
    assert_eq!(clicks(&w), 3);

    // The first one of a new week counts for that week.
    w.today.set(FRIDAY + 3);
    w.tell([game_started(3)]);
    assert_eq!(clicks(&w), 1);

    // A fixed look and the other theme don't count.
    let old_school = Preferences {
        theme: Theme::OldSchool,
        ..Default::default()
    };
    let mut fixed = Window::new().with_accounts();
    fixed.harness.state_mut().prefs.play_button.look = Look::Worn;
    for mut w in [wearing(0, old_school), fixed] {
        w.click("Play");
        w.tell([game_started(1), Event::Idle]);
        assert_eq!(w.harness.state().prefs.play_button.clicks, 0);
    }
}

#[test]
fn play_becomes_new_calmly_in_a_new_week() {
    let mut w = wearing(30, Preferences::default());
    let shown = |w: &Window| w.harness.state().wearing.shown;
    assert_eq!(shown(&w), 1.0);
    w.today.set(FRIDAY + 3);
    w.harness.step();
    w.harness.step();
    assert!(shown(&w) > 0.3, "{}", shown(&w));
    // It goes on by itself, and then leaves the computer alone.
    assert_eq!(rest(&w), Duration::ZERO);
    w.harness.run_steps(40);
    assert_eq!(shown(&w), 0.0);
    assert!(rest(&w) > Duration::ZERO);
    assert_eq!(w.preferences().play_button.clicks, 0);

    // At once when the system is set to show less movement.
    let mut w = wearing(30, Preferences::default());
    w.harness.state().less_motion.store(true, Ordering::Relaxed);
    w.today.set(FRIDAY + 3);
    w.harness.step();
    w.harness.step();
    assert_eq!(shown(&w), 0.0);
}

#[test]
fn a_worn_play_is_drawn_with_its_wear() {
    let corners = |clicks| -> usize {
        let w = wearing(clicks, Preferences::default());
        let play = w.harness.get_by_label("Play").rect();
        let shapes = w.harness.output().shapes.iter();
        let meshes = shapes.filter_map(|clipped| match &clipped.shape {
            Shape::Mesh(mesh) if play.expand(1.0).contains(mesh.calc_bounds().center()) => {
                Some(mesh.vertices.len())
            }
            _ => None,
        });
        meshes.sum()
    };
    let (new, used, old) = (corners(0), corners(10), corners(30));
    assert!(new < used && used < old, "{new}, {used}, {old}");
}

#[test]
fn the_play_button_is_chosen_in_the_settings() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Play button");
    assert!(is_chosen(&w, "Play button: Wears with use"));
    assert!(is_chosen(&w, "How fast it wears: Normally"));
    assert!(is_chosen(&w, "New again: Every month"));
    w.click("Play button: Old");
    assert_eq!(w.preferences().play_button.look, Look::Old);
    assert!(!w.sees("How fast it wears"));
    w.click("Play button: Wears with use");
    w.click("How fast it wears: Slowly");
    w.click("New again: Every week");
    let expected = PlayButton {
        look: Look::WearsWithUse,
        speed: Speed::Slowly,
        renewal: Renewal::EveryWeek,
        since: FRIDAY,
        ..Default::default()
    };
    assert_eq!(w.preferences().play_button, expected);
    w.click("Change: Theme");
    w.click("Theme: Old School");
    w.click("Change: Play button");
    assert!(w.sees("Only wears in the RuneScape theme"));
    assert!(!w.sees("How fast it wears"));
    // It is still chosen for the other theme.
    assert_eq!(w.preferences().play_button, expected);
}

#[test]
fn a_scroll_bar_in_the_settings_moves_nothing() {
    for size in [SIZE, vec2(720.0, 560.0)] {
        let mut w = Window::new().with_accounts();
        w.harness.set_size(size);
        w.settle();
        open_settings(&mut w, "Play button");
        let places = |w: &Window| {
            ["New", "Lightly used", "Worn", "Old", "Wears with use"].map(|look| {
                w.harness
                    .get_by_label(&format!("Play button: {look}"))
                    .rect()
            })
        };
        w.click("Play button: Old");
        w.harness.run_steps(40);
        let without = places(&w);
        w.click("Play button: Wears with use");
        w.harness.run_steps(40);
        assert_eq!(places(&w), without, "{size}");
        // It is next to the choices, not on them.
        let right = places(&w)[4].right();
        let bar = egui::pos2(right + 5.0, places(&w)[4].bottom() + 20.0);
        let all = w.harness.output().shapes.iter();
        let bars = all.filter(|shape| match &shape.shape {
            Shape::Rect(rect) => rect.rect.width() < 12.0 && rect.rect.contains(bar),
            _ => false,
        });
        assert!(bars.count() > 0, "{size}");
    }
}

#[test]
fn the_banner_of_a_god_is_chosen_in_the_settings() {
    let mut w = Window::new().with_accounts();
    let bronze = theme::now().main.top;
    open_settings(&mut w, "Banner");
    assert!(is_chosen(&w, "Banner: None"));
    // There is nothing to choose a style for.
    w.click("Colours: Full");
    assert_eq!(w.preferences().god_style, GodStyle::Subtle);
    w.scroll_and_click("Banner: Breach");
    assert_eq!(w.preferences().god, Some(God::Breach));
    assert!(is_chosen(&w, "Banner: Breach") && !is_chosen(&w, "Banner: None"));
    assert_ne!(theme::now().main.top, bronze);
    let frame = theme::now().frame;
    w.click("Colours: Full");
    assert_eq!(w.preferences().god_style, GodStyle::Full);
    assert_ne!(theme::now().frame, frame);
    w.scroll_and_click("Banner: Zaros (RS3)");
    assert_eq!(w.preferences().god, Some(God::ZarosRs3));

    // A background of your own goes before the wall of the god.
    assert_eq!(w.harness.state().wall_shown(), None);
    w.click("Change: Background");
    assert!(is_chosen(&w, "Stone wall Of Zaros (RS3)"));
    w.click("Castle wall");
    w.settle();
    assert_eq!(w.preferences().background, Background::Castle);
    assert_eq!(w.harness.state().wall_shown(), Some(Background::Castle));
    assert!(!is_chosen(&w, "Stone wall Of Zaros (RS3)"));
    w.click("Rough wall Of Zaros (RS3)");
    assert_eq!(w.harness.state().wall_shown(), None);
    assert_eq!(w.preferences().background, Background::Plain);
    assert_eq!(w.preferences().god_wall, GodWall::Rough);
    w.click("Change: Banner");
    w.scroll_and_click("Banner: None");
    assert_eq!(w.preferences().god, None);
    assert_eq!(theme::now().main.top, bronze);
    w.click("Change: Background");
    assert!(is_chosen(&w, "Plain"));
}

/// A window with the banner of a god.
fn with_god(god: God, style: GodStyle, prefs: Preferences) -> Window {
    let prefs = Preferences {
        god: Some(god),
        god_style: style,
        ..prefs
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web, ExampleWeb, SIZE, &prefs).with_accounts();
    w.settle();
    w
}

#[test]
fn the_wall_behind_a_banner_is_chosen_in_the_settings() {
    let walls = |w: &Window| {
        let pictures = &w.harness.state().god_pictures;
        let walls = pictures.iter().filter_map(|(piece, picture)| match piece {
            Piece::Wall(wall) => Some((*wall, matches!(picture, Picture::Ready(_)))),
            _ => None,
        });
        walls.collect::<Vec<_>>()
    };
    let mut w = with_god(God::Breach, GodStyle::Subtle, Preferences::default());
    assert_eq!(walls(&w), [(GodWall::Stone, true)]);
    open_settings(&mut w, "Background");
    assert!(is_chosen(&w, "Stone wall Of Breach") && !w.sees("Plain"));
    for (name, wall) in [
        ("Smooth wall Of Breach", GodWall::Smooth),
        ("Rough wall Of Breach", GodWall::Rough),
    ] {
        w.click(name);
        w.settle();
        assert!(is_chosen(&w, name));
        assert_eq!(w.preferences().god_wall, wall);
        assert_eq!(walls(&w).len(), 3);
        assert!(walls(&w).contains(&(wall, true)));
    }
    // Only the chosen one is kept.
    w.press(Key::Escape);
    w.settle();
    assert_eq!(walls(&w), [(GodWall::Rough, true)]);
}

#[test]
fn the_wall_before_it_stays_until_another_one_is_loaded() {
    let mut w = with_god(God::Breach, GodStyle::Subtle, Preferences::default());
    open_settings(&mut w, "Background");
    w.click("Smooth wall Of Breach");
    w.settle();
    let app = w.harness.state_mut();
    let Some(Picture::Ready(smooth)) = app.god_pictures.get(&Piece::Wall(GodWall::Smooth)) else {
        panic!("no smooth wall");
    };
    let smooth = smooth.id();
    // One that takes long.
    app.god_pictures
        .insert(Piece::Wall(GodWall::Rough), Picture::Loading);
    app.prefs.god_wall = GodWall::Rough;
    for _ in 0..10 {
        // In another order each time.
        let app = w.harness.state_mut();
        app.god_pictures = std::mem::take(&mut app.god_pictures).into_iter().collect();
        w.harness.run_steps(1);
        let wall = w
            .harness
            .output()
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(mesh)
                    if mesh.calc_bounds().width() > 1200.0
                        && mesh.texture_id != egui::TextureId::default() =>
                {
                    Some(mesh.texture_id)
                }
                _ => None,
            });
        assert_eq!(wall, Some(smooth));
    }
}

#[test]
fn the_stone_below_the_top_bar_is_as_large_without_a_god() {
    let stone = |w: &Window| {
        let shapes = w.harness.output().shapes.iter();
        let mut found = shapes.filter_map(|clipped| match &clipped.shape {
            Shape::Path(path) if path.points.len() == 6 => Some(path.visual_bounding_rect()),
            _ => None,
        });
        found.next().expect("no stone")
    };
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        let web = FakeWeb::default();
        let mut without = Window::remembering(web, ExampleWeb, SIZE, &prefs).with_accounts();
        let mut with = with_god(God::Saradomin, GodStyle::Subtle, prefs);
        for page in ["Home", "Quick launch"] {
            if page != "Home" {
                with.click(page);
                without.click(page);
            }
            assert_eq!(stone(&without), stone(&with), "{theme:?}, {page}");
        }
    }
}

#[test]
fn a_banner_moves_nothing_on_home_and_in_quick_launch() {
    let sizes = [SIZE, vec2(1240.0, 1100.0), vec2(720.0, 560.0)];
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in sizes {
            let places = |god: Option<God>| {
                let prefs = Preferences {
                    theme,
                    god,
                    ..Default::default()
                };
                let web = FakeWeb::default();
                let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
                w.tell([game_started(1), Event::Idle]);
                let on_home = [
                    "Play",
                    "Character: Stonecutter, Main#1234",
                    "Game client: RuneLite",
                    "Community website",
                    "Account and character settings",
                ]
                .map(|name| w.harness.get_by_label(name).rect());
                let cut = cut_off(&w);
                w.click("Quick launch");
                let row = w.harness.get_by_label("Play RuneLite as Copperling").rect();
                (on_home, cut, row)
            };
            let without = places(None);
            assert_eq!(places(Some(God::Saradomin)), without, "{theme:?} {size}");
        }
    }
}

#[test]
fn only_the_pictures_that_are_shown_are_kept() {
    let pieces = |w: &Window| {
        let pictures = &w.harness.state().god_pictures;
        assert!(pictures.values().all(|p| matches!(p, Picture::Ready(_))));
        pictures.len()
    };
    let mut w = Window::new().with_accounts();
    w.settle();
    assert_eq!(pieces(&w), 0);
    open_settings(&mut w, "Banner");
    w.settle();
    w.scroll_and_click("Banner: Armadyl");
    w.scroll_and_click("Banner: Breach");
    w.settle();
    assert!(pieces(&w) > 10);
    // The other parts need none of them.
    w.click("Change: Theme");
    w.settle();
    assert_eq!(pieces(&w), 4);
    w.click("Change: Banner");
    w.settle();
    assert!(pieces(&w) > 10);
    w.press(Key::Escape);
    w.settle();
    // The wall, the cloth, and the symbol there and in the top bar.
    assert_eq!(pieces(&w), 4);
    w.harness.state_mut().prefs.god = None;
    w.harness.run_steps(3);
    assert_eq!(pieces(&w), 0);
    // While nothing changes there is nothing to do.
    let mut w = with_god(God::Xeric, GodStyle::Full, Preferences::default());
    assert!(rest(&w) > Duration::ZERO);
    // The page opens at the banner that hangs.
    open_settings(&mut w, "Banner");
    w.harness.run_steps(60);
    let (xeric, style) = (
        w.harness.get_by_label("Banner: Xeric").rect(),
        "Colours: Full",
    );
    assert!(xeric.top() > w.harness.get_by_label(style).rect().bottom());
    assert!(xeric.bottom() < 770.0, "{xeric}");
    assert!(rest(&w) > Duration::ZERO);
}

/// A text in the window.
struct Painted {
    text: String,
    place: Rect,
    color: Color32,
    lines: usize,
}

fn painted(w: &Window) -> Vec<Painted> {
    fn look(shape: &Shape, found: &mut Vec<Painted>) {
        match shape {
            // A text comes after its shadow.
            Shape::Vec(all) => all.iter().for_each(|shape| look(shape, found)),
            Shape::Text(text) => {
                let section = text.galley.job.sections.first();
                let color = section.map_or(text.fallback_color, |section| section.format.color);
                let color = match color {
                    Color32::PLACEHOLDER => text.fallback_color,
                    color => color,
                };
                found.push(Painted {
                    text: text.galley.text().to_owned(),
                    place: text.visual_bounding_rect(),
                    color: text.override_text_color.unwrap_or(color),
                    lines: text.galley.rows.len(),
                });
            }
            _ => {}
        }
    }
    let mut found = vec![];
    for shape in &w.harness.output().shapes {
        look(&shape.shape, &mut found);
    }
    found
}

#[test]
fn the_text_on_the_cloth_is_painted_easy_to_read() {
    // The colour of the cloth at this height. Its picture only makes it darker.
    let cloth = |w: &Window, text: Rect| {
        let shapes = &w.harness.output().shapes;
        let cloth = shapes.iter().find_map(|clipped| match &clipped.shape {
            Shape::Mesh(mesh) => {
                let place = mesh.calc_bounds();
                let hangs = place.left() > 800.0 && place.height() > 600.0;
                (hangs && place.contains_rect(text)).then(|| mesh.vertices.clone())
            }
            _ => None,
        });
        let corners = cloth.expect("no cloth behind the text");
        let y = text.center().y;
        let above = corners.iter().rfind(|corner| corner.pos.y <= y).unwrap();
        let below = corners.iter().find(|corner| corner.pos.y > y).unwrap();
        let part = (y - above.pos.y) / (below.pos.y - above.pos.y);
        above.color.lerp_to_gamma(below.color, part)
    };
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for god in [God::KreathTakla, God::Saradomin] {
            let prefs = Preferences {
                theme,
                ..Default::default()
            };
            let mut w = with_god(god, GodStyle::Subtle, prefs);
            w.tell([game_started(1), Event::Idle]);
            let texts = painted(&w);
            for name in ["Old School", "Online", "Community website"] {
                let on_panel =
                    |text: &&Painted| text.text.starts_with(name) && text.place.left() > 900.0;
                let text = texts.iter().rfind(on_panel).expect(name);
                let found = theme::contrast(text.color, cloth(&w, text.place));
                assert!(found >= 4.5, "{theme:?}, {god:?}, {name}: {found}");
            }
        }
    }
}

/// How much of the cloth can be seen, from 0 to 1.
fn cloth_down(w: &Window) -> f32 {
    let shapes = &w.harness.output().shapes;
    let cloth = shapes.iter().find_map(|clipped| match &clipped.shape {
        Shape::Mesh(mesh) => {
            let place = mesh.calc_bounds();
            let hangs = place.left() > 800.0 && place.height() > 600.0;
            hangs.then(|| (clipped.clip_rect.bottom() - place.top()) / place.height())
        }
        _ => None,
    });
    cloth.expect("no cloth")
}

/// Lets this many seconds go by, in small steps.
fn pass(w: &mut Window, seconds: f64) {
    for _ in 0..(seconds * 20.0) as usize {
        let time = w.harness.ctx.input(|i| i.time);
        w.harness.input_mut().time = Some(time + 0.05);
        w.harness.step();
    }
    w.harness.input_mut().time = None;
}

#[test]
fn the_banner_comes_down_with_a_download() {
    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    assert_eq!(cloth_down(&w), 1.0);
    w.click("Play");
    let places = |w: &Window| {
        ["Character: Stonecutter, Main#1234", "Community website"]
            .map(|name| w.harness.get_by_label(name).rect())
    };
    let before = places(&w);
    w.tell([Event::Progress(0.1)]);
    // It rolls up first.
    pass(&mut w, 3.5);
    let down = cloth_down(&w);
    assert!((0.09..0.13).contains(&down), "{down}");
    assert!(w.sees("Downloading 10%"));
    w.tell([Event::Progress(0.6)]);
    let down = cloth_down(&w);
    assert!(down < 0.3, "no jump: {down}");
    pass(&mut w, 4.0);
    let down = cloth_down(&w);
    assert!((0.59..0.63).contains(&down), "{down}");
    assert_eq!(places(&w), before);
    // It stands still, and so does the window until there is something to say.
    assert!(rest(&w) > Duration::ZERO);
    // Without internet it stops, and the banner just hangs.
    w.tell([Event::Error("No internet".into()), Event::Idle]);
    pass(&mut w, 2.5);
    assert_eq!(cloth_down(&w), 1.0);
}

#[test]
fn a_short_download_also_rolls_the_banner_up_and_lets_it_drop() {
    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    w.click("Play");
    // Done before the banner is up, and the game has started too.
    w.events.send(Event::Progress(0.5)).unwrap();
    pass(&mut w, 0.1);
    w.events.send(Event::Progress(1.0)).unwrap();
    pass(&mut w, 0.1);
    w.events.send(Event::Idle).unwrap();
    let mut highest = 1.0_f32;
    for _ in 0..10 {
        pass(&mut w, 0.05);
        highest = highest.min(cloth_down(&w));
    }
    assert!(highest < 0.08, "{highest}");
    pass(&mut w, 1.5);
    assert_eq!(cloth_down(&w), 1.0);
    assert!(!rest(&w).is_zero());
}

#[test]
fn the_banner_stays_for_a_start_without_a_download_and_with_less_movement() {
    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    w.click("Play");
    pass(&mut w, 1.0);
    assert!(w.sees("Starting…"));
    assert_eq!(cloth_down(&w), 1.0);

    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    w.harness.state().less_motion.store(true, Ordering::Relaxed);
    w.click("Play");
    w.tell([Event::Progress(0.2)]);
    pass(&mut w, 3.0);
    assert_eq!(cloth_down(&w), 1.0);
}

#[test]
fn play_says_when_no_data_comes_in() {
    // Also without a banner.
    let mut w = Window::new().with_accounts();
    w.click("Play");
    w.tell([Event::Progress(0.42)]);
    pass(&mut w, 4.0);
    assert!(w.sees("Downloading 42%"));
    assert!(rest(&w) <= Duration::from_secs(2));
    pass(&mut w, 1.5);
    assert!(w.sees("Waiting for data…"));
    w.tell([Event::Progress(0.43)]);
    assert!(w.sees("Downloading 43%"));
    // Everything is there and is only unpacked.
    w.tell([Event::Progress(1.0)]);
    pass(&mut w, 6.0);
    assert!(w.sees("Downloading 100%"));
}

#[test]
fn a_hidden_window_still_knows_that_data_came_in() {
    let mut w = Window::new().with_accounts();
    w.click("Play");
    w.tell([Event::Progress(0.1)]);
    // The clock of egui stands still while nothing is drawn.
    let ctx = w.harness.ctx.clone();
    w.events.send(Event::Progress(0.7)).unwrap();
    let mut frame = eframe::Frame::_new_kittest();
    eframe::App::logic(w.harness.state_mut(), &ctx, &mut frame);
    let time = ctx.input(|i| i.time);
    w.harness.input_mut().time = Some(time + 60.0);
    w.harness.step();
    assert!(w.sees("Downloading 70%"));
}

#[test]
fn the_banner_only_follows_a_game_that_starts() {
    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    w.harness
        .state_mut()
        .send(Task::UpdateRs3, Command::UpdateRs3);
    w.tell([Event::Progress(0.3)]);
    pass(&mut w, 3.0);
    assert_eq!(cloth_down(&w), 1.0);
    w.tell([Event::Idle]);

    // From Quick launch to Home it is at once where it has to be.
    w.click("Quick launch");
    w.click("Play RuneLite as Stonecutter");
    w.tell([Event::Progress(0.3)]);
    pass(&mut w, 3.0);
    // Nothing is painted there for a banner that nobody sees.
    w.tell([Event::Progress(0.6)]);
    assert!(!rest(&w).is_zero());
    w.harness.get_by_label("Home").click();
    w.harness.step();
    w.harness.step();
    let down = cloth_down(&w);
    assert!((0.59..0.63).contains(&down), "{down}");
}

#[test]
fn another_banner_drops_when_it_is_chosen() {
    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    open_settings(&mut w, "Banner");
    w.harness.run_steps(60);
    w.harness.get_by_label("Banner: Seren").click();
    w.harness.step();
    w.harness.step();
    let first = cloth_down(&w);
    assert!(first < 0.5, "{first}");
    pass(&mut w, 2.0);
    assert_eq!(cloth_down(&w), 1.0);
    // The other style is the same banner.
    w.harness.get_by_label("Colours: Full").click();
    w.harness.step();
    w.harness.step();
    assert_eq!(cloth_down(&w), 1.0);
}

/// The place of the symbol and its shadow in the Play panel.
fn symbol_on_cloth(w: &Window) -> Option<Rect> {
    let shapes = w.harness.output().shapes.iter();
    let mut found = shapes.filter_map(|clipped| match &clipped.shape {
        Shape::Vec(both) => both.last().map(Shape::visual_bounding_rect),
        _ => None,
    });
    found.find(|place| place.left() > 940.0 && place.height() > 90.0)
}

#[test]
fn running_games_are_on_top_of_a_symbol_that_stays() {
    for (theme, style) in [
        (Theme::RuneScape, GodStyle::Subtle),
        (Theme::OldSchool, GodStyle::Full),
    ] {
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        let mut w = with_god(God::Saradomin, style, prefs);
        let before = symbol_on_cloth(&w).expect("no symbol");
        for id in 1..=5 {
            w.tell([game_started(id), Event::Idle]);
            assert_eq!(symbol_on_cloth(&w), Some(before), "{theme:?}, {id}");
        }
        // Every line is on the backdrop, and nothing of the rest of the panel is.
        let shapes = &w.harness.output().shapes;
        let place = |name: &str| {
            let texts = painted(&w);
            let on_panel = |text: &&Painted| text.text == name && text.place.left() > 900.0;
            texts.iter().rfind(on_panel).expect(name).place
        };
        let title = place("Running now: 5");
        let backdrop = shapes.iter().find_map(|clipped| match &clipped.shape {
            Shape::Rect(rect) if rect.rect.contains_rect(title) && rect.rect.left() > 935.0 => {
                Some((rect.rect, rect.fill))
            }
            _ => None,
        });
        let (backdrop, fill) = backdrop.expect("no backdrop");
        assert!(backdrop.top() > place("Account and character settings").bottom());
        assert!(backdrop.contains_rect(place("RuneLite")));
        let white = Color32::WHITE.blend(fill);
        for text in painted(&w) {
            if backdrop.contains_rect(text.place) && text.color != Color32::BLACK {
                let found = theme::contrast(text.color, white);
                assert!(found >= 4.5, "{theme:?}, {}: {found}", text.text);
            }
        }
    }
}

#[test]
fn the_symbol_stays_while_the_play_panel_scrolls() {
    // With room for the symbol, and without. Where the list of games has room
    // to scroll, the rest stays.
    for (height, has_room, scrolls) in [(850.0, true, false), (560.0, false, true)] {
        let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
        w.harness.set_size(vec2(1240.0, height));
        w.settle();
        let before = symbol_on_cloth(&w);
        assert_eq!(before.is_some(), has_room, "{height}");
        w.tell((1..=8).map(game_started).chain([Event::Idle]));
        let link = |w: &Window| {
            let texts = painted(w);
            let link = texts.iter().find(|text| text.text == "Community website");
            link.map(|text| text.place.top())
        };
        let top = link(&w);
        w.harness.hover_at(egui::pos2(1090.0, 400.0));
        for _ in 0..10 {
            w.harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -30.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            w.harness.run_steps(3);
            assert_eq!(symbol_on_cloth(&w), before, "{height}");
        }
        assert_eq!(link(&w) != top, scrolls, "{height}");
    }
}

#[test]
fn a_menu_is_easy_to_read_under_the_mouse() {
    let prefs = Preferences {
        theme: Theme::OldSchool,
        ..Default::default()
    };
    let mut w = with_god(God::MenaphitePantheon, GodStyle::Full, prefs);
    w.click("Accounts");
    let texts = painted(&w);
    let manage = texts.iter().rfind(|text| text.text == "Manage").unwrap();
    let found = theme::contrast(manage.color, theme::now().menu.blend(theme::HOVER));
    assert!(found >= 4.5, "{found}");
}

#[test]
fn the_names_of_the_banners_are_never_broken() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        // The last one is what zooming in can reach.
        for size in [SIZE, vec2(720.0, 560.0), vec2(650.0, 460.0)] {
            for god in [
                God::MenaphitePantheon,
                God::DragonkinNecrosyrtes,
                God::Huzamogaarb,
                God::Garagorshuun,
            ] {
                let prefs = Preferences {
                    theme,
                    god: Some(god),
                    ..Default::default()
                };
                let web = FakeWeb::default();
                let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
                open_settings(&mut w, "Banner");
                w.harness.run_steps(60);
                let texts = painted(&w);
                assert!(texts.iter().any(|text| text.text == god.name()), "{god:?}");
                for Painted {
                    text: name, lines, ..
                } in texts
                {
                    let is_god = God::ALL.iter().any(|god| god.name() == name);
                    let most = name.split(' ').count().min(2);
                    assert!(
                        !is_god || lines <= most,
                        "{theme:?}, {size}, {name}: {lines}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_colours_of_a_god_stay_at_the_next_start_and_in_another_theme() {
    let plain = [Theme::RuneScape, Theme::OldSchool].map(|theme| {
        theme::recolor(&egui::Context::default(), theme);
        theme::now().frame
    });
    let mut w = with_god(God::Breach, GodStyle::Full, Preferences::default());
    assert_ne!(theme::now().frame, plain[0]);
    open_settings(&mut w, "Theme");
    w.click("Theme: Old School");
    assert_eq!(w.preferences().theme, Theme::OldSchool);
    assert_ne!(theme::now().frame, plain[1]);
}

#[test]
fn a_chosen_background_goes_before_the_wall_of_a_god() {
    let walls = |w: &Window| {
        let pieces = w.harness.state().god_pictures.keys();
        pieces.filter(|p| matches!(p, Piece::Wall(_))).count()
    };
    let prefs = Preferences {
        background: Background::Castle,
        ..Default::default()
    };
    for style in [GodStyle::Subtle, GodStyle::Full] {
        let mut w = with_god(God::Armadyl, style, prefs.clone());
        assert_eq!(w.harness.state().wall_shown(), Some(Background::Castle));
        // What nobody sees is not kept.
        w.harness.run_steps(3);
        assert_eq!(walls(&w), 0);
        // A click on the chosen one takes it away, as always.
        open_settings(&mut w, "Background");
        w.click("Castle wall");
        w.press(Key::Escape);
        w.settle();
        assert_eq!(w.preferences().background, Background::Plain);
        assert_eq!(walls(&w), 1);
    }
}

#[test]
fn a_click_on_the_small_lodestone_opens_its_choices() {
    for (theme, size) in [
        (Theme::RuneScape, SIZE),
        (Theme::OldSchool, vec2(720.0, 560.0)),
    ] {
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        let mut w = with_god(God::Seren, GodStyle::Subtle, prefs);
        w.harness.set_size(size);
        w.settle();
        open_settings(&mut w, "Theme");
        // It is above the middle of the buttons. How large it is and where it
        // starts follow from a text in it.
        let tabs = ["Change: Theme", "Change: Play button"];
        let [first, last] = tabs.map(|tab| w.harness.get_by_label(tab).rect());
        let middle = (first.left() + last.right()) / 2.0;
        let texts = painted(&w);
        let news = texts.iter().find(|text| text.text == "News").unwrap();
        let scale = (middle - news.place.left()) / (620.0 - 477.0);
        let corner = egui::pos2(middle, news.place.center().y) - vec2(620.0, 237.0) * scale;
        let at = |x: f32, y: f32| corner + vec2(x, y) * scale;
        for (place, part, choice) in [
            (at(1085.0, 238.0), "Play button", ""),
            (at(916.0, 200.0), "Background", "Castle wall"),
            (at(1085.0, 160.0), "Banner", "Banner: None"),
            (at(500.0, 30.0), "Theme", "Theme: RuneScape"),
        ] {
            w.harness.hover_at(place);
            w.harness.run_steps(2);
            w.harness.drag_at(place);
            w.harness.drop_at(place);
            w.harness.run_steps(4);
            assert!(
                is_chosen(&w, &format!("Change: {part}")),
                "{theme:?}, {part}"
            );
            assert!(w.sees(choice), "{theme:?}, {choice}");
        }
    }
}

#[test]
fn nothing_moves_from_one_part_of_the_makeover_to_the_other() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIZE, vec2(720.0, 560.0)] {
            let prefs = Preferences {
                theme,
                ..Default::default()
            };
            let mut w = with_god(God::Seren, GodStyle::Subtle, prefs);
            w.harness.set_size(size);
            w.settle();
            let mut places = Vec::new();
            for part in ["Theme", "Banner", "Background", "Play button"] {
                open_settings(&mut w, part);
                w.settle();
                let names = ["General", "Change: Theme", "Change: Play button"];
                places.push(names.map(|name| w.harness.get_by_label(name).rect()));
                if part == "Banner" {
                    let style = w.harness.get_by_label("Colours").rect().center().y;
                    let choice = w.harness.get_by_label("Colours: Full").rect().center().y;
                    assert!((style - choice).abs() < 2.0, "{theme:?}: {style}, {choice}");
                }
                w.press(Key::Escape);
            }
            assert!(
                places.iter().all(|place| *place == places[0]),
                "{theme:?}, {size:?}: {places:#?}"
            );
        }
    }
}

#[test]
fn a_whole_choice_fits_in_every_window() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        // Its name has two lines in some of them.
        let mut w = with_god(God::MenaphitePantheon, GodStyle::Subtle, prefs);
        for (size, has_example) in [
            (vec2(650.0, 460.0), false),
            (vec2(720.0, 560.0), true),
            // Four banners in a row, as wide as they can be.
            (vec2(737.0, 560.0), true),
            (vec2(1000.0, 620.0), true),
            (vec2(1240.0, 560.0), true),
            (SIZE, true),
        ] {
            w.harness.set_size(size);
            w.harness.run_steps(4);
            for (part, above, choice) in [
                ("Banner", "Colours: Full", "Banner: Menaphite Pantheon"),
                (
                    "Background",
                    "Change: Theme",
                    "Smooth wall Of Menaphite Pantheon",
                ),
            ] {
                let about = format!("{theme:?}, {size}, {part}");
                open_settings(&mut w, part);
                w.harness.run_steps(10);
                let [above, choice] =
                    [above, choice].map(|name| w.harness.get_by_label(name).rect());
                // What can be seen of the list.
                let top = above.bottom() + 18.0;
                let bottom = (size.y - 12.0).min((size.y + 690.0) / 2.0) - 18.0;
                let space = egui::Rangef::new(top, bottom);
                // With the line around it for the keyboard.
                let whole = match part {
                    "Banner" => choice.expand(1.5),
                    _ => choice,
                };
                assert!(space.contains(whole.top()), "{about}: {whole}, {space:?}");
                assert!(
                    space.contains(whole.bottom()),
                    "{about}: {whole}, {space:?}"
                );
                let example = painted(&w).iter().any(|text| text.text == "News");
                assert_eq!(example, has_example, "{about}");
                w.press(Key::Escape);
            }
        }
    }
}

#[test]
fn a_wall_says_whose_it_is_in_every_window() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        let mut w = with_god(God::MenaphitePantheon, GodStyle::Subtle, prefs);
        open_settings(&mut w, "Background");
        for size in [vec2(650.0, 460.0), vec2(720.0, 560.0), SIZE] {
            w.harness.set_size(size);
            for god in God::ALL {
                w.harness.state_mut().prefs.god = Some(*god);
                w.harness.run_steps(2);
                let cut = cut_off(&w);
                assert!(cut.is_empty(), "{theme:?}, {size}: {cut:?}");
            }
        }
    }
}

#[test]
fn the_makeover_itself_never_scrolls() {
    for height in [460.0, 560.0, 590.0, 600.0, 610.0, 700.0] {
        let mut w = with_god(God::Seren, GodStyle::Subtle, Preferences::default());
        w.harness.set_size(vec2(1240.0, height));
        w.settle();
        open_settings(&mut w, "Banner");
        let tab = |w: &Window| w.harness.get_by_label("Change: Theme").rect();
        let before = tab(&w);
        w.harness.hover_at(before.center());
        w.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -60.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        w.harness.run_steps(20);
        assert_eq!(tab(&w), before, "{height}");
    }
}

#[test]
fn the_wear_can_be_seen_without_the_small_lodestone() {
    for (size, is_below) in [(vec2(650.0, 460.0), true), (SIZE, false)] {
        let mut w = Window::new().with_accounts();
        w.harness.set_size(size);
        w.settle();
        open_settings(&mut w, "Play button");
        w.settle();
        // In the order in which they are painted, so the real one comes first.
        let texts = painted(&w);
        let last = |name: &str| texts.iter().rposition(|text| text.text == name).unwrap();
        assert!(last("Play") > last("Launcher settings"), "{size}");
        assert_eq!(last("Play") > last("Theme"), is_below, "{size}");
    }
}

#[test]
fn news_without_a_picture_looks_the_same_in_the_small_lodestone() {
    let castles = |w: &Window| {
        let Some(Picture::Ready(castle)) = w.harness.state().previews.get(&Background::Castle)
        else {
            panic!("no castle");
        };
        let castle = castle.id();
        let all = w.harness.output().shapes.iter();
        all.filter(|shape| shape.shape.texture_id() == castle)
            .count()
    };
    let mut w = Window::new().with_accounts();
    w.settle();
    let before = castles(&w);
    assert!(before > 0);
    open_settings(&mut w, "Theme");
    assert_eq!(castles(&w), before + 1);
}

#[test]
fn a_background_says_that_it_is_loading() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Background");
    assert!(!w.sees("Official wall Loading…"));
    w.harness.state_mut().wall_wanted = Some(Background::Official);
    w.harness.run_steps(2);
    assert!(w.sees("Official wall Loading…"));
}

#[test]
fn play_is_small_in_the_small_lodestone() {
    for size in [SIZE, vec2(720.0, 560.0)] {
        let prefs = Preferences {
            theme: Theme::OldSchool,
            ..Default::default()
        };
        let web = FakeWeb::default();
        let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
        let height = |w: &Window| {
            let mut all = painted(w).into_iter();
            let play = all.rfind(|text| text.text == "Play");
            play.expect("Play").place.height()
        };
        let real = height(&w);
        open_settings(&mut w, "Theme");
        let small = height(&w);
        assert!(small < real * 0.6, "{size}: {small} of {real}");
    }
}

#[test]
fn the_walls_of_kreath_takla_have_words_of_their_own() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIZE, vec2(720.0, 560.0)] {
            let prefs = Preferences {
                theme,
                ..Default::default()
            };
            let mut w = with_god(God::KreathTakla, GodStyle::Subtle, prefs);
            w.harness.set_size(size);
            w.settle();
            open_settings(&mut w, "Background");
            for tile in [
                "Smooth wall It spreads...",
                "Stone wall From beyond...",
                "Rough wall It consumes... all...",
            ] {
                assert!(w.sees(tile), "{theme:?}, {size}: {tile}");
            }
            assert!(!w.sees("Of Kreath Takla"));
            let cut = cut_off(&w);
            assert!(!cut.iter().any(|text| text.contains("...")), "{cut:?}");
        }
    }
}

#[test]
fn the_settings_open_where_you_left_them() {
    let mut w = Window::new().with_accounts();
    let open = |w: &mut Window| {
        w.click("Settings");
        w.settle();
    };
    open(&mut w);
    assert!(w.sees("Theme: RuneScape"));
    w.click("Startup and closing");
    w.press(Key::Escape);
    open(&mut w);
    assert!(w.sees("Start Lodestone when you sign in"));
    // Also which part of Lodestone was changed last.
    w.click("Makeover Mage");
    w.click("Change: Background");
    w.press(Key::Escape);
    open(&mut w);
    assert!(is_chosen(&w, "Change: Background"));
    w.click("Startup and closing");
    // Also after another view.
    w.press(Key::Escape);
    w.click("Quick launch");
    open(&mut w);
    assert!(w.sees("Start Lodestone when you sign in"));
}

/// Whether this one of several choices is the chosen one.
fn is_chosen(w: &Window, name: &str) -> bool {
    // Home behind the settings can have the same one.
    let node = w.harness.get_all_by_label(name).last().unwrap();
    node.accesskit_node().toggled() == Some(Toggled::True)
}

#[test]
fn starting_by_itself_follows_the_systems_list() {
    let text = "Start Lodestone when you sign in to your computer";
    let mut w = Window::new().with_accounts();
    let shown = |w: &Window| {
        let node = w.harness.get_by_label(text);
        node.accesskit_node().toggled() == Some(Toggled::True)
    };
    w.click("Settings");
    w.click("Startup and closing");
    assert!(!shown(&w), "off until switched on");
    w.click(text);
    assert!(shown(&w) && w.startup.is_on());
    // Switched off somewhere else.
    w.press(Key::Escape);
    *w.startup.0.lock().unwrap() = false;
    w.click("Settings");
    w.click("Startup and closing");
    assert!(!shown(&w));
    *w.startup.1.lock().unwrap() = true;
    w.click(text);
    assert!(!shown(&w));
    assert!(w.sees("starts by itself: not allowed"));
}

#[test]
fn a_message_goes_away_also_behind_a_game_but_an_error_stays() {
    let mut w = Window::new().with_accounts();
    let input = w.harness.input_mut();
    let window = input.viewports.entry(ViewportId::ROOT).or_default();
    window.focused = Some(false);
    let later = |w: &mut Window, seconds: f64| {
        let time = w.harness.ctx.input(|i| i.time);
        w.harness.input_mut().time = Some(time + seconds);
        w.harness.run_steps(2);
    };
    w.tell([Event::Info("Launched Stonecutter".into())]);
    later(&mut w, 5.0);
    assert!(w.sees("Launched Stonecutter"));
    later(&mut w, 3.0);
    assert!(!w.sees("Launched Stonecutter"));
    w.tell([Event::Error("It failed".into())]);
    later(&mut w, 60.0);
    assert!(w.sees("It failed"));
}

#[test]
fn a_message_that_came_just_before_the_window_is_back_is_seen() {
    let mut w = Window::new().with_accounts();
    w.events.send(Event::Info("Signed in".into())).unwrap();
    // All that eframe runs while it is hidden. The clock of egui stands still.
    let ctx = w.harness.ctx.clone();
    let mut frame = eframe::Frame::_new_kittest();
    eframe::App::logic(w.harness.state_mut(), &ctx, &mut frame);
    let time = ctx.input(|i| i.time);
    w.harness.input_mut().time = Some(time + 60.0);
    w.harness.run_steps(2);
    assert!(w.sees("Signed in"));
    // One from long before isn't news any more.
    w.events.send(Event::Info("Old news".into())).unwrap();
    eframe::App::logic(w.harness.state_mut(), &ctx, &mut frame);
    let message = w.harness.state_mut().message.as_mut().unwrap();
    message.said = Instant::now().checked_sub(Duration::from_secs(8)).unwrap();
    w.harness.run_steps(2);
    assert!(!w.sees("Old news"));
}

#[test]
fn a_waiting_game_starts_while_the_window_is_hidden() {
    let mut w = simple(FakeWeb::default());
    w.tell([Event::AccountsChanged(accounts()), Event::Idle]);
    w.click("Play RuneLite as Stonecutter");
    w.click("Play RuneLite as Lone Pine");
    assert!(w.commands.try_recv().is_ok());
    assert!(w.commands.try_recv().is_err(), "one at a time");
    w.events.send(Event::Idle).unwrap();
    // All that eframe runs then.
    let ctx = w.harness.ctx.clone();
    let mut frame = eframe::Frame::_new_kittest();
    eframe::App::logic(w.harness.state_mut(), &ctx, &mut frame);
    assert!(w.commands.try_recv().is_ok());
}

#[test]
fn closing_goes_to_the_tray_only_when_chosen() {
    let mut w = Window::new().with_accounts();
    // What the window asks of the system after an event in one frame.
    let after = |w: &mut Window, event: Option<ViewportEvent>| {
        let input = w.harness.input_mut();
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.events = event.into_iter().collect();
        w.harness.step();
        let output = &w.harness.output().viewport_output[&ViewportId::ROOT];
        let commands = output.commands.clone();
        let input = w.harness.input_mut();
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.events.clear();
        commands
    };
    let close = Some(ViewportEvent::Close);
    let stays = ViewportCommand::CancelClose;
    assert!(!after(&mut w, close).contains(&stays), "closes by default");

    let has_icon = |w: &Window| *w.tray.0.lock().unwrap();
    assert!(!has_icon(&w));
    w.harness.state_mut().prefs.close_to_tray = true;
    w.harness.state_mut().update_tray();
    assert!(has_icon(&w), "also while the window is open");
    let asked = after(&mut w, close);
    assert!(asked.contains(&stays) && asked.contains(&ViewportCommand::Visible(false)));
    assert!(has_icon(&w));
    // Nothing is loaded for a window that nobody sees.
    w.harness.state_mut().servers_asked_at.clear();
    after(&mut w, None);
    assert!(w.harness.state().servers_asked_at.is_empty());
    w.tray.1.lock().unwrap().push(Asked::Open);
    let asked = after(&mut w, None);
    assert!(asked.contains(&ViewportCommand::Visible(true)));
    assert!(asked.contains(&ViewportCommand::Focus));
    assert!(!w.harness.state().servers_asked_at.is_empty());
    assert!(has_icon(&w), "it keeps its place");

    after(&mut w, close);
    w.tray.1.lock().unwrap().push(Asked::Quit);
    assert!(after(&mut w, None).contains(&ViewportCommand::Close));
    assert!(!after(&mut w, close).contains(&stays), "quits for real");

    w.harness.state_mut().prefs.close_to_tray = false;
    w.harness.state_mut().update_tray();
    assert!(!has_icon(&w));
}

#[test]
fn the_tray_icon_is_there_from_the_start_when_chosen() {
    for close_to_tray in [false, true] {
        let prefs = Preferences {
            close_to_tray,
            ..Default::default()
        };
        let web = FakeWeb::default();
        let w = Window::remembering(web.clone(), web, SIZE, &prefs);
        assert_eq!(*w.tray.0.lock().unwrap(), close_to_tray);
    }
}

#[test]
fn news_that_failed_comes_soon_after_the_internet_is_back() {
    let web = FakeWeb::default();
    *web.offline.lock().unwrap() = true;
    let mut w = Window::with(web.clone(), web, SIZE);
    w.settle();
    *w.web.offline.lock().unwrap() = false;
    let time = w.harness.ctx.input(|i| i.time);
    w.harness.input_mut().time = Some(time + 61.0);
    w.harness.run_steps(1);
    w.settle();
    let end = Instant::now() + Duration::from_secs(10);
    while !w.sees("Post 1,") && Instant::now() < end {
        w.harness.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(w.sees("Post 1,"));
}

#[test]
fn everything_works_with_the_keyboard() {
    let mut w = Window::new().with_accounts();
    // Tabs, accounts, settings, then the play panel.
    for _ in 0..3 {
        w.press(Key::Tab);
    }
    assert!(w.harness.get_by_label("Dragonwilds").is_focused());
    w.harness.get_by_label("Settings").focus();
    w.harness.run_steps(2);
    w.press(Key::Enter);
    assert!(
        w.harness
            .get_by_label("Close Launcher settings")
            .is_focused()
    );
    let dialog = w
        .harness
        .get_by_role_and_label(Role::Dialog, "Launcher settings");
    assert!(dialog.accesskit_node().is_modal());
    // The keyboard stays inside the dialog.
    for _ in 0..12 {
        w.press(Key::Tab);
        assert!(!w.harness.get_by_label("Accounts").is_focused());
    }
    w.press(Key::Escape);
    assert!(!w.sees("Launcher settings"));
    assert!(w.harness.get_by_label("Settings").is_focused());

    w.harness
        .get_by_label("Character: Stonecutter, Main#1234")
        .focus();
    w.harness.run_steps(2);
    w.press(Key::Enter);
    w.press(Key::ArrowDown);
    w.press(Key::ArrowDown);
    w.press(Key::Enter);
    assert!(!w.sees("Character: Stonecutter, Main#1234"));
}

/// With Enter on `button`, which is then called `after`.
fn press_with_the_keyboard(w: &mut Window, button: &str, after: &str) {
    w.harness.get_by_label(button).focus();
    w.harness.run_steps(2);
    w.press(Key::Enter);
    w.harness.run_steps(2);
    let node = w.harness.get_by_label(after);
    assert!(node.is_focused(), "{after}");
}

#[test]
fn the_keyboard_stays_on_a_button_that_was_just_used() {
    let mut w = simple(FakeWeb::default());
    let (play, busy) = (
        "Play RuneLite as Stonecutter",
        "Starting RuneLite as Stonecutter",
    );
    press_with_the_keyboard(&mut w, play, busy);
    let node = w.harness.get_by_label(busy);
    assert!(
        node.accesskit_node().is_disabled(),
        "said to be unavailable"
    );
    // Enter again starts nothing more.
    w.press(Key::Enter);
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
    assert!(w.commands.try_recv().is_err());
    // The next character is right behind it.
    w.press(Key::Tab);
    let next = w.harness.get_by_label("Play RuneScape as Copperling");
    assert!(next.is_focused());
    w.tell([Event::Idle]);

    let sign_in = "Sign in to Old one#9012 again";
    press_with_the_keyboard(&mut w, sign_in, sign_in);
    w.tell([Event::Idle]);
    w.click("Home");
    press_with_the_keyboard(&mut w, "Play", "Starting…");
    w.tell([Event::Idle]);
    assert!(w.harness.get_by_label("Play").is_focused());
    open_settings(&mut w, "Old School");
    let configure = "Configure RuneLite";
    press_with_the_keyboard(&mut w, configure, configure);
}

#[test]
fn the_keyboard_goes_back_to_the_button_of_a_closed_menu() {
    let mut w = Window::new().with_accounts();
    let field = "Character: Stonecutter, Main#1234";
    for button in ["Accounts", field] {
        w.harness.get_by_label(button).focus();
        w.harness.run_steps(2);
        w.press(Key::Enter);
        w.press(Key::ArrowDown);
        assert!(!w.harness.get_by_label(button).is_focused(), "{button}");
        w.press(Key::Escape);
        w.harness.run_steps(2);
        assert!(w.harness.get_by_label(button).is_focused(), "{button}");
    }
    w.press(Key::Tab);
    w.harness.get_by_label(field).focus();
    w.harness.run_steps(2);
    for key in [Key::Enter, Key::ArrowDown, Key::ArrowDown, Key::Enter] {
        w.press(key);
    }
    w.harness.run_steps(2);
    let now = w.harness.get_by_label_contains("Character: ");
    assert!(now.is_focused());
    // With the mouse, nothing gets a ring around it.
    w.click("Accounts");
    w.press(Key::Escape);
    w.harness.run_steps(2);
    assert!(!w.harness.get_by_label("Accounts").is_focused());
}

#[test]
fn messages_go_away_but_errors_stay() {
    let mut w = Window::new().with_accounts();
    let later = |w: &mut Window| {
        w.harness.input_mut().time = Some(w.harness.ctx.input(|i| i.time) + 8.0);
        w.harness.run_steps(2);
    };
    w.tell([Event::Info("Signed in.".into())]);
    assert!(w.sees("Signed in."));
    later(&mut w);
    assert!(!w.sees("Signed in."));
    w.tell([Event::Error("Couldn’t start it.".into())]);
    later(&mut w);
    assert!(w.sees("Couldn’t start it."));
    w.click("Close message");
    assert!(!w.sees("Couldn’t start it."));
}

#[test]
fn a_stopped_worker_is_told() {
    let mut w = Window::new().with_accounts();
    w.events = channel().0;
    w.harness.run_steps(3);
    assert!(w.sees("restart Lodestone"));
    let play = w.harness.get_by_label("Play");
    assert!(play.accesskit_node().is_disabled());
}

#[test]
fn zooming_in_stops_where_the_parts_no_longer_fit() {
    let web = FakeWeb::default();
    let mut w = Window::with(web.clone(), web, vec2(720.0, 560.0));
    for _ in 0..12 {
        let zoom = w.harness.ctx.zoom_factor() + 0.1;
        w.harness.ctx.set_zoom_factor(zoom);
        w.harness.run_steps(3);
    }
    assert!((1.0..1.25).contains(&w.harness.ctx.zoom_factor()));
}

/// Screen readers open a menu with a request of their own.
#[test]
fn a_screen_reader_can_open_the_menus() {
    let mut w = Window::new().with_accounts();
    for (name, inside) in [
        ("Character: Stonecutter, Main#1234", "Lone Pine"),
        ("Accounts", "Add Jagex account"),
    ] {
        for (action, expected) in [(Action::Expand, true), (Action::Collapse, false)] {
            let button = w.harness.get_by_label(name);
            let (target_node, target_tree) = button.accesskit_node().locate();
            w.harness
                .event(eframe::egui::Event::AccessKitActionRequest(ActionRequest {
                    action,
                    target_node,
                    target_tree,
                    data: None,
                }));
            w.harness.run_steps(4);
            assert_eq!(w.sees(inside), expected, "{name}");
        }
        w.click(name);
        w.harness.get_by_label(inside).click_accesskit();
        w.harness.run_steps(4);
        let left = w.harness.query_by_label(inside);
        assert!(left.is_none(), "{name} closes after a choice");
    }
}

#[test]
fn texts_in_the_character_field_never_overlap() {
    let mut w = Window::new();
    let mut long = accounts();
    for account in &mut long {
        account.nickname = "Twelveletter#12345".into();
        account.needs_sign_in = true;
    }
    w.tell([Event::AccountsChanged(long), Event::Idle]);
    let field = w.harness.get_by_label_contains("Character: ").rect();
    let mut found: Vec<eframe::egui::Rect> = vec![];
    fn look(shape: &Shape, found: &mut Vec<eframe::egui::Rect>) {
        match shape {
            // A text and its shadow.
            Shape::Vec(both) => look(both.last().unwrap(), found),
            Shape::Text(text) => found.push(text.visual_bounding_rect()),
            _ => {}
        }
    }
    for shape in &w.harness.output().shapes {
        look(&shape.shape, &mut found);
    }
    found.retain(|text| field.contains_rect(*text));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(!found[0].intersects(found[1]), "{found:?}");
}

#[test]
fn a_running_character_is_marked_where_you_choose_it() {
    let mut w = Window::new().with_accounts();
    w.tell([Event::GameStarted {
        character_id: "a-Copperling".into(),
        id: 1,
        character: "Copperling".into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    }]);
    w.click("Character: Stonecutter, Main#1234");
    w.click("Copperling, running");
    // Running now says it already.
    assert!(w.sees("Character: Copperling, Main#1234"));
    assert!(!w.sees("RuneLite running"));
    w.tell([closed(1)]);
    assert!(!w.sees("RuneLite running"));
}

/// Nothing may move when another tab opens.
#[test]
fn everything_stays_in_place_on_other_tabs() {
    let mut w = Window::new().with_accounts();
    let place = |w: &Window, name: &str| w.harness.get_by_label(name).rect();
    let (play, link) = (place(&w, "Play"), place(&w, "Community website"));
    assert!(w.sees("Game client"));
    w.click("RuneScape");
    assert_eq!(place(&w, "Play"), play);
    assert_eq!(place(&w, "Community website"), link);
    assert!(!w.sees("Game client"));
    w.click("Dragonwilds");
    assert_eq!(place(&w, "Play on Steam"), play);
    assert_eq!(place(&w, "Community website"), link);
    assert!(!w.sees("Character") && !w.sees("Game client"));
}

/// Screen readers need a name for everything that can be clicked. Returns how
/// much there is.
fn all_have_names_and_fit(w: &Window, place: &str) -> usize {
    let window = w.harness.ctx.viewport_rect();
    let mut found = 0;
    for node in w.harness.root().children_recursive() {
        let info = node.accesskit_node();
        let kinds = [
            Role::Button,
            Role::Link,
            Role::Tab,
            Role::ComboBox,
            Role::RadioButton,
            Role::CheckBox,
            Role::Switch,
            Role::TextInput,
            Role::MenuItem,
        ];
        if !kinds.contains(&info.role()) {
            continue;
        }
        found += 1;
        let name = info.label().unwrap_or_default();
        assert!(!name.is_empty(), "{place}: no name: {info:?}");
        let rect = node.rect();
        let size = rect.size().min_elem();
        assert!(size >= 36.0, "{place}: {name} is small: {rect}");
        assert!(
            rect.left() >= 0.0 && rect.right() <= window.right(),
            "{place}: {name} is outside: {rect}"
        );
    }
    found
}

#[test]
fn everything_to_click_has_a_name_and_fits_the_window() {
    for (size, theme) in [
        (SIZE, Theme::RuneScape),
        (vec2(720.0, 560.0), Theme::RuneScape),
        (SIZE, Theme::OldSchool),
        (vec2(720.0, 560.0), Theme::OldSchool),
    ] {
        let web = FakeWeb::default();
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
        assert!(all_have_names_and_fit(&w, "Home") >= 12);
        for (_, page) in crate::ui::settings::PAGES {
            open_settings(&mut w, page);
            let found = all_have_names_and_fit(&w, page);
            assert!(found > crate::ui::settings::PAGES.len(), "{page}: {found}");
            w.press(Key::Escape);
        }
        for part in ["Theme", "Banner", "Background", "Play button"] {
            open_settings(&mut w, part);
            all_have_names_and_fit(&w, part);
            w.press(Key::Escape);
            w.press(Key::Escape);
        }
        w.click("Quick launch");
        w.settle();
        assert!(all_have_names_and_fit(&w, "Quick launch") >= 5);
    }
}

#[test]
fn a_long_notice_can_be_read_in_full() {
    let web = FakeWeb::default();
    let text = "The servers go down for an update. ".repeat(11);
    *web.notice.lock().unwrap() = format!(r#"{{"psaEnabled":true,"psaMessage":"{text}"}}"#);
    let size = vec2(720.0, 560.0);
    let mut w = Window::finding(web.clone(), web, size, b"{}").with_accounts();
    let is_cut = |w: &Window| cut_off(w).iter().any(|text| text.contains("go down"));
    assert!(is_cut(&w));
    let name = format!("Old School: {}", text.trim());
    w.click(&name);
    assert!(!is_cut(&w));
    w.settle();
    w.click(&name);
    assert!(is_cut(&w));
}

/// News that nobody can mistake for real, with pictures made of Lodestone's own
/// background.
struct ExampleWeb;

impl Web for ExampleWeb {
    fn get(&self, url: &Url, _: u64, _: &dyn Fn(u64)) -> Result<Reply, DownloadError> {
        let picture = |n: u32| {
            let ruin = include_bytes!("../../assets/backgrounds/ruin.jpg");
            let ruin = image::load_from_memory(ruin).unwrap();
            let (w, h) = (ruin.width() / 2, ruin.height() / 2);
            let part = ruin.crop_imm(n % 3 * w / 2, n % 2 * h, w, h);
            let coloured = part.huerotate(n as i32 * 50).brighten(20).to_rgb8();
            crate::feeds::pictures::to_jpeg(&coloured).unwrap()
        };
        let number = url.path().trim_start_matches('/').parse();
        let body = if let Ok(n) = number {
            picture(n)
        } else if url.as_str() == servers::WORLD_LIST {
            worlds()
        } else if url.as_str() == servers::TOTAL {
            TOTAL.into()
        } else if url.path().contains("news") {
            let item = |n: usize| {
                let day = 23 - n;
                format!(
                    "<item><title>Example of a news post</title>\
                     <pubDate>Mon, {day} Dec 2026 00:00:00 GMT</pubDate>\
                     <link>https://example.com/{n}</link>\
                     <enclosure url='https://cdn.runescape.com/{n}'/></item>"
                )
            };
            let items: String = (1..=7).map(item).collect();
            format!("<rss><channel>{items}</channel></rss>").into_bytes()
        } else {
            return Err(DownloadError::Http("nothing here".into()));
        };
        Ok(Reply {
            body,
            ..Default::default()
        })
    }
    fn head(&self, _: &Url) -> Result<Reply, DownloadError> {
        unreachable!()
    }
}

/// `cargo test pictures_of_every_light -- --ignored` with LODESTONE_PICTURES
/// set to a folder.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_of_every_light() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let announced = r#"{"psaEnabled":true,"psaMessage":"Reboot today at 11:30 UTC."}"#;
    let off = r#"{"playDisabled":true,"psaEnabled":false}"#;
    for (name, silent, notice) in [
        ("online", None, ""),
        ("announced", None, announced),
        ("offline", Some("oldschool"), ""),
        ("switched-off", None, off),
        ("unknown", Some(""), ""),
    ] {
        let web = FakeWeb::default();
        *web.silent.lock().unwrap() = silent.into_iter().collect();
        *web.notice.lock().unwrap() = notice.into();
        *web.written.lock().unwrap() = Some("Wed, 23 Dec 2099 10:00:58 GMT".into());
        let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
        for view in ["full", "simple"] {
            if view == "simple" {
                w.click("Quick launch");
                w.harness.set_size(SIMPLE_SIZE);
            }
            w.settle();
            let picture = w.harness.render().unwrap();
            let file = folder.join(format!("light-{name}-{view}.png"));
            picture.save(file).unwrap();
        }
    }
}

/// `cargo test pictures_of_the_update_notice -- --ignored` with
/// LODESTONE_PICTURES set to a folder.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_of_the_update_notice() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let announced = r#"{"psaEnabled":true,"psaMessage":"Reboot today at 11:30 UTC."}"#;
    for (name, notice) in [("alone", ""), ("with-maintenance", announced)] {
        let web = FakeWeb::default();
        *web.newest.lock().unwrap() = Some("v99.0.0".into());
        *web.notice.lock().unwrap() = notice.into();
        *web.written.lock().unwrap() = Some("Wed, 23 Dec 2099 10:00:58 GMT".into());
        let mut w = Window::with(web.clone(), web.clone(), SIZE).with_accounts();
        let shoot = |w: &mut Window, view: &str| {
            w.settle();
            let picture = w.harness.render().unwrap();
            let file = folder.join(format!("update-{name}-{view}.png"));
            picture.save(file).unwrap();
        };
        shoot(&mut w, "full");
        w.click("Settings");
        shoot(&mut w, "settings");
        w.click("About");
        shoot(&mut w, "about");
        w.press(Key::Escape);
        w.click("Quick launch");
        w.harness.set_size(SIMPLE_SIZE);
        shoot(&mut w, "simple");
        open_settings(&mut w, "About");
        shoot(&mut w, "simple-about");
        w.harness.state_mut().prefs.check_for_updates = false;
        w.harness.state_mut().forget_update();
        shoot(&mut w, "simple-about-off");
        *web.newest.lock().unwrap() = Some(concat!("v", env!("CARGO_PKG_VERSION")).into());
        w.click("Check for a new version now");
        w.harness.state_mut().check_clicked_at = Some(f64::MAX);
        shoot(&mut w, "simple-about-checking");
        w.harness.state_mut().check_clicked_at = None;
        shoot(&mut w, "simple-about-newest");

        // The same when Lodestone can replace itself.
        let mut w = Window::with_update();
        w.harness.set_size(SIMPLE_SIZE);
        shoot(&mut w, "self-offer");
        w.click(UPDATE);
        *w.updater.received.lock().unwrap() = 0.42;
        w.until("42%");
        shoot(&mut w, "self-download");
        open_settings(&mut w, "About");
        shoot(&mut w, "self-about");
        w.press(Key::Escape);
        w.click("Play");
        *w.updater.fetched.lock().unwrap() = Some(Ok(()));
        w.until("Waiting to install");
        shoot(&mut w, "self-waiting");
        w.tell([Event::Idle]);
        w.until("Installing");
        shoot(&mut w, "self-installing");
        let why = "macOS didn’t allow it — allow Lodestone in System Settings, Privacy & Security, App Management";
        *w.updater.installed.lock().unwrap() = Some(Err(UpdateError::Install(why.into())));
        w.until("didn’t allow it");
        shoot(&mut w, "self-failed");
    }
}

/// `cargo test pictures_of_moving_characters -- --ignored` with
/// LODESTONE_PICTURES set to a folder.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_of_moving_characters() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let shoot = |w: &mut Window, name: &str| {
        let picture = w.harness.render().unwrap();
        picture.save(folder.join(format!("{name}.png"))).unwrap();
    };
    let mut all = accounts();
    all[0].characters.push(Character {
        account_id: "a-Willow Bend".into(),
        display_name: "Willow Bend".into(),
    });
    let (first, last) = ("Move Stonecutter, 1 of 3", "Move Willow Bend, 3 of 3");
    let mut w = Window::with(FakeWeb::default(), ExampleWeb, SIZE);
    w.tell([Event::AccountsChanged(all), Event::Idle]);
    w.settle();
    open_settings(&mut w, "Characters");
    w.click("Show Copperling");
    w.settle();
    shoot(&mut w, "characters");
    drag(&mut w, last, first, |w| shoot(w, "characters-dragging"));
    let (first, second) = ("Move Main#1234, 1 of 3", "Move Ironman#5678, 2 of 3");
    drag(&mut w, first, second, |w| shoot(w, "accounts-dragging"));
    w.press(Key::Escape);
    w.click("Quick launch");
    w.harness.set_size(SIMPLE_SIZE);
    w.settle();
    shoot(&mut w, "simple");
    w.harness.set_size(vec2(720.0, 560.0));
    open_settings(&mut w, "Characters");
    w.settle();
    shoot(&mut w, "characters-small");
}

/// `cargo test pictures_of_the_play_button -- --ignored` with
/// LODESTONE_PICTURES set to a folder: every look, and its settings.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_of_the_play_button() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let shoot = |w: &mut Window, name: &str| {
        w.harness.run_steps(40);
        let picture = w.harness.render().unwrap();
        picture.save(folder.join(format!("{name}.png"))).unwrap();
    };
    for clicks in [0, 1, 5, 10, 20, 30] {
        let mut w = wearing(clicks, Preferences::default());
        shoot(&mut w, &format!("play-{clicks:02}"));
        w.harness.set_pixels_per_point(2.0);
        w.harness.set_size(SIZE);
        shoot(&mut w, &format!("play-{clicks:02}-sharp"));
    }
    let mut w = wearing(20, Preferences::default());
    w.harness.get_by_label("Play").hover();
    shoot(&mut w, "play-hover");
    w.click("Play");
    w.tell([Event::Progress(0.62)]);
    shoot(&mut w, "play-download");
    open_settings(&mut w, "Makeover Mage");
    shoot(&mut w, "play-settings");
    w.harness.set_size(vec2(720.0, 560.0));
    shoot(&mut w, "play-settings-small");
    w.click("Theme: Old School");
    shoot(&mut w, "play-settings-old-school");
}

/// `cargo test pictures_of_a_banner -- --ignored` with LODESTONE_PICTURES set
/// to a folder.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_of_a_banner_that_comes_down() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let skins = [
        (Theme::RuneScape, God::Saradomin, GodStyle::Subtle),
        (Theme::RuneScape, God::KreathTakla, GodStyle::Subtle),
        (Theme::OldSchool, God::Zamorak, GodStyle::Full),
    ];
    for (theme, god, style) in skins {
        let prefs = Preferences {
            theme,
            ..Default::default()
        };
        let mut w = with_god(god, style, prefs);
        w.click("Play");
        for percent in [2, 15, 45, 78, 97] {
            w.tell([Event::Progress(percent as f32 / 100.0)]);
            pass(&mut w, 3.5);
            let picture = w.harness.render().unwrap();
            let name = format!("down-{god:?}-{percent:02}.png");
            picture.save(folder.join(name)).unwrap();
        }
    }
}

/// `cargo test pictures_of_the_gods -- --ignored` with LODESTONE_PICTURES set
/// to a folder: some gods in every view.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_of_the_gods() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let shoot = |w: &mut Window, name: &str| {
        w.settle();
        w.harness.run_steps(10);
        let picture = w.harness.render().unwrap();
        picture.save(folder.join(format!("{name}.png"))).unwrap();
    };
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for god in [
            God::Saradomin,
            God::Zamorak,
            God::KreathTakla,
            God::Breach,
            God::MenaphitePantheon,
            God::ZarosRs3,
        ] {
            for style in [GodStyle::Subtle, GodStyle::Full] {
                let prefs = Preferences {
                    theme,
                    ..Default::default()
                };
                let mut w = with_god(god, style, prefs);
                w.tell([game_started(1), Event::Idle]);
                shoot(&mut w, &format!("{theme:?}-{god:?}-{style:?}"));
                if god == God::Saradomin {
                    w.click("Settings");
                    w.click("Change: Banner");
                    shoot(&mut w, &format!("{theme:?}-page-{style:?}"));
                    w.press(Key::Escape);
                    w.harness.set_size(vec2(720.0, 560.0));
                    shoot(&mut w, &format!("{theme:?}-small-{style:?}"));
                    open_settings(&mut w, "Background");
                    shoot(&mut w, &format!("{theme:?}-backgrounds-{style:?}"));
                    w.click("Castle wall");
                    w.settle();
                    w.click("Change: Banner");
                    shoot(&mut w, &format!("{theme:?}-covered-page-{style:?}"));
                    w.press(Key::Escape);
                    w.harness.set_size(SIZE);
                    shoot(&mut w, &format!("{theme:?}-covered-{style:?}"));
                    w.harness.state_mut().choose_wall(Background::Plain);
                    w.harness.set_size(SIMPLE_SIZE);
                    w.click("Quick launch");
                    shoot(&mut w, &format!("{theme:?}-quick-{style:?}"));
                }
            }
        }
    }
}

#[test]
#[ignore = "writes pictures"]
fn pictures_of_the_makeover() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    for (n, (theme, size, god, style)) in [
        (
            Theme::RuneScape,
            SIZE,
            Some(God::Saradomin),
            GodStyle::Subtle,
        ),
        (Theme::OldSchool, SIZE, Some(God::Zamorak), GodStyle::Full),
        (Theme::RuneScape, vec2(720.0, 560.0), None, GodStyle::Subtle),
        (
            Theme::OldSchool,
            vec2(720.0, 560.0),
            Some(God::Guthix),
            GodStyle::Subtle,
        ),
        (
            Theme::RuneScape,
            vec2(720.0, 560.0),
            Some(God::KreathTakla),
            GodStyle::Subtle,
        ),
        (
            Theme::OldSchool,
            SIZE,
            Some(God::KreathTakla),
            GodStyle::Subtle,
        ),
        (Theme::RuneScape, SIZE, Some(God::Guthix), GodStyle::Subtle),
        (
            Theme::RuneScape,
            vec2(1000.0, 620.0),
            Some(God::Armadyl),
            GodStyle::Subtle,
        ),
        (
            Theme::OldSchool,
            vec2(1240.0, 560.0),
            Some(God::Armadyl),
            GodStyle::Subtle,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let prefs = Preferences {
            theme,
            god,
            god_style: style,
            god_wall: match god {
                Some(God::Guthix) => GodWall::Rough,
                _ => GodWall::default(),
            },
            ..Default::default()
        };
        let mut w =
            Window::remembering(FakeWeb::default(), ExampleWeb, size, &prefs).with_accounts();
        for part in ["Theme", "Banner", "Background", "Play button"] {
            open_settings(&mut w, part);
            w.harness.run_steps(40);
            let picture = w.harness.render().unwrap();
            picture
                .save(folder.join(format!("{n}-{part}.png")))
                .unwrap();
            w.press(Key::Escape);
        }
    }
}

/// `cargo test pictures_of_every_state -- --ignored` with LODESTONE_PICTURES
/// set to a folder: today's real news in every state of the window.
#[test]
#[ignore = "uses the internet and writes pictures to look at"]
fn pictures_of_every_state() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let shoot = |w: &mut Window, name: &str| {
        w.settle();
        let picture = w.harness.render().unwrap();
        picture.save(folder.join(format!("{name}.png"))).unwrap();
    };
    let window = |size| Window::with(FakeWeb::default(), HttpWeb::without_redirects(), size);
    let started = Event::GameStarted {
        character_id: "a-Copperling".into(),
        id: 1,
        character: "Copperling".into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    };
    let versions = Event::SettingsChanged {
        runelite_app: None,
        runelite_found: None,
        runelite_version: Some("2.7.6".into()),
        rs3_version: None,
        old_school_version: Some("243.3".into()),
    };

    let mut w = window(SIZE);
    w.tell([Event::AccountsChanged(vec![]), Event::Idle]);
    shoot(&mut w, "first-start");
    w = w.with_accounts();
    w.tell([versions, started]);
    shoot(&mut w, "main");
    w.harness.hover_at(eframe::egui::pos2(300.0, 600.0));
    shoot(&mut w, "hover");
    w.click("Character: Stonecutter, Main#1234");
    shoot(&mut w, "characters");
    w.press(Key::Escape);
    w.click("Accounts");
    shoot(&mut w, "accounts");
    w.click("Ironman#5678: Manage");
    shoot(&mut w, "account");
    w.click("Remove Ironman#5678…");
    shoot(&mut w, "remove");
    w.press(Key::Escape);
    w.click("Settings");
    shoot(&mut w, "settings-general");
    w.harness.state_mut().prefs.close_to_tray = true;
    for page in [
        "Startup and closing",
        "Graphics",
        "Old School",
        "RuneScape",
        "Dragonwilds",
        "About",
    ] {
        // The tab behind the dialog has the same name.
        let label = w.harness.get_all_by_label(page).last().unwrap();
        label.click();
        w.harness.run_steps(4);
        shoot(&mut w, &format!("settings-{page}"));
    }
    w.press(Key::Escape);
    if !crate::platform::CHOOSES_RUNELITE {
        let jar = PathBuf::from("C:/Users/Someone/runelite/client/build/libs/client-shaded.jar");
        w.harness.state_mut().prefs.runelite_jar = Some(jar);
    }
    open_settings(&mut w, "Old School");
    write(&mut w, "RuneLite launch command", "gamemoderun");
    w.press(Key::Tab);
    w.harness
        .get_by_label("RuneLite launch command")
        .scroll_to_me();
    shoot(&mut w, "settings-advanced");
    w.harness
        .state_mut()
        .choose_wall(Background::OfficialTorches);
    write(&mut w, "RuneLite launch command", "gamemoderun %command%");
    w.press(Key::Escape);
    shoot(&mut w, "own-jar");
    for (wall, name) in [
        (Background::GreenRuin, "wall-green"),
        (Background::TealRuin, "wall-teal"),
        (Background::BlueRuin, "wall-blue"),
        (Background::PurpleRuin, "wall-purple"),
        (Background::PinkRuin, "wall-pink"),
    ] {
        w.harness.state_mut().choose_wall(wall);
        shoot(&mut w, name);
    }
    w.click("Play");
    w.tell([Event::Progress(0.62)]);
    shoot(&mut w, "downloading");
    w.tell([
        Event::Idle,
        Event::Error(
            "Couldn’t start RuneLite — it isn’t signed by its makers. Try again later.".into(),
        ),
    ]);
    shoot(&mut w, "error");
    w.click("Close message");
    w.click("RuneScape");
    shoot(&mut w, "runescape");
    w.click("Dragonwilds");
    shoot(&mut w, "dragonwilds");
    w.click("Quick launch");
    w.harness.set_size(SIMPLE_SIZE);
    shoot(&mut w, "simple");
    w.harness.state_mut().prefs.old_school_client = Client::OldSchool;
    shoot(&mut w, "simple-official");
    open_settings(&mut w, "Old School");
    w.press(Key::Escape);
    w.harness.state_mut().prefs.old_school_client = Client::RuneLite;
    w.harness.run_steps(4);
    w.click("Play RuneLite as Stonecutter");
    w.click("Play RuneLite as Lone Pine");
    w.tell([Event::Progress(0.62)]);
    shoot(&mut w, "simple-starting");
    w.harness
        .get_by_label("Play RuneScape as Copperling")
        .focus();
    shoot(&mut w, "simple-keyboard");
    w.tell([Event::Idle, Event::Idle, Event::AccountsChanged(vec![])]);
    shoot(&mut w, "simple-first-start");

    let mut w = window(vec2(720.0, 560.0)).with_accounts();
    shoot(&mut w, "small");
    w.click("Settings");
    shoot(&mut w, "small-settings");
    w.harness
        .get_all_by_label("Change: Background")
        .last()
        .unwrap()
        .click();
    w.harness.run_steps(4);
    shoot(&mut w, "small-background");

    // The longest texts and many accounts, on a small sharp screen.
    let web = FakeWeb::default();
    let message = "All game worlds will be taken offline. ".repeat(10);
    *web.notice.lock().unwrap() =
        format!(r#"{{"playDisabled":false,"psaEnabled":true,"psaMessage":"{message}"}}"#);
    let mut w = Window::with(web.clone(), web, vec2(720.0, 560.0));
    let long = "A very long Jagex account name that goes on and on";
    let many = (0..20).map(|n| AccountEntry {
        sub: n.to_string(),
        nickname: format!("{long} {n}"),
        characters: vec![Character {
            account_id: n.to_string(),
            display_name: format!("{long} {n}"),
        }],
        needs_sign_in: n % 2 == 1,
    });
    let error = Event::Error(format!(
        "Couldn’t start it — {}",
        "and then some more. ".repeat(12)
    ));
    w.tell([Event::AccountsChanged(many.collect()), Event::Idle, error]);
    w.harness.set_pixels_per_point(2.0);
    w.harness.set_size(vec2(720.0, 560.0));
    shoot(&mut w, "long");
    w.click("Close message");
    w.click(&format!("Character: {long} 0, {long} 0"));
    shoot(&mut w, "long-characters");
    w.press(Key::Escape);
    w.click("Accounts");
    shoot(&mut w, "long-accounts");
    w.click(&format!("{long} 0: Manage"));
    shoot(&mut w, "long-account");
    w.press(Key::Escape);
    w.click("Quick launch");
    shoot(&mut w, "long-simple");
    w.click("Home");
    w.harness.get_by_label("Settings").focus();
    shoot(&mut w, "keyboard");

    let web = FakeWeb::default();
    *web.notice.lock().unwrap() = r#"{"playDisabled":true,"psaEnabled":true,"psaMessage":"9.00 am UTC: Worlds offline for about 30 minutes for this week's update."}"#.into();
    let mut w = Window::with(web.clone(), web.clone(), SIZE).with_accounts();
    shoot(&mut w, "notice");
    w.harness.get_by_label("Close Old School notice").focus();
    shoot(&mut w, "notice-close");
    *web.notice.lock().unwrap() =
        r#"{"psaEnabled":true,"psaMessage":"Reboot today at 11:30 UTC."}"#.into();
    *web.written.lock().unwrap() = Some("Wed, 23 Dec 2099 10:00:58 GMT".into());
    *web.silent.lock().unwrap() = vec!["lobby", "world"];
    let mut w = Window::with(web.clone(), web.clone(), SIZE).with_accounts();
    shoot(&mut w, "announced");
    w.click("Quick launch");
    w.harness.set_size(SIMPLE_SIZE);
    shoot(&mut w, "simple-status");
    *web.offline.lock().unwrap() = true;
    let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
    shoot(&mut w, "offline");
}

#[cfg(windows)]
#[test]
fn choosing_the_tray_shows_the_icon_at_once() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Startup and closing");
    for (next, icon) in [("Keep it in the system tray", true), ("Quit", false)] {
        w.click(&format!("When you close Lodestone: {next}"));
        assert_eq!(*w.tray.0.lock().unwrap(), icon);
        assert_eq!(w.preferences().close_to_tray, icon);
    }
}

impl Window {
    /// With a newer Lodestone, which this one can replace itself by.
    fn with_update() -> Self {
        let web = FakeWeb::default();
        *web.newest.lock().unwrap() = Some("v99.0.0".into());
        let mut w = Self::with(web.clone(), web, SIZE).with_accounts();
        w.harness.state_mut().updater = Some(w.updater.clone());
        w.settle();
        w
    }

    fn until(&mut self, text: &str) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.sees(text) {
            assert!(Instant::now() < end, "never says {text}");
            std::thread::sleep(Duration::from_millis(5));
            self.harness.run_steps(1);
        }
    }

    /// What the window asks of the system after this event.
    fn after(&mut self, event: ViewportEvent) -> Vec<ViewportCommand> {
        let input = self.harness.input_mut();
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.events = vec![event];
        self.harness.step();
        let output = &self.harness.output().viewport_output[&ViewportId::ROOT];
        let commands = output.commands.clone();
        let input = self.harness.input_mut();
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.events.clear();
        commands
    }

    /// Whether the window was asked to close, within some frames.
    fn closes(&mut self) -> bool {
        (0..40).any(|_| {
            std::thread::sleep(Duration::from_millis(5));
            self.harness.step();
            let output = &self.harness.output().viewport_output[&ViewportId::ROOT];
            output.commands.contains(&ViewportCommand::Close)
        })
    }
}

const UPDATE: &str = "Update Lodestone and open it again";

#[test]
fn an_update_is_downloaded_installed_and_opened() {
    let mut w = Window::with_update();
    assert!(!w.sees("Download the new Lodestone"));
    w.click("What is new in this version");
    assert_eq!(w.opened(1), [update::PAGE]);
    w.harness.state_mut().prefs.close_to_tray = true;
    w.click(UPDATE);
    *w.updater.received.lock().unwrap() = 0.425;
    w.until("Downloading Lodestone 99.0.0: 42%");
    // The notice can't be closed meanwhile, and About tells the same.
    assert!(!w.sees("Close update notice"));
    open_settings(&mut w, "About");
    assert!(w.sees("Lodestone closes when it is ready, and opens again"));
    w.press(Key::Escape);
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    w.until("Installing Lodestone 99.0.0…");
    assert!(!w.sees("Cancel the update"));
    // Closing halfway could leave an update that isn't whole.
    let stays = ViewportCommand::CancelClose;
    assert!(w.after(ViewportEvent::Close).contains(&stays));
    // Nor quitting from the tray, which closes the window too.
    w.tray.1.lock().unwrap().push(Asked::Quit);
    w.harness.step();
    assert!(w.after(ViewportEvent::Close).contains(&stays));
    assert!(w.reopen.borrow().is_none());
    *w.updater.installed.lock().unwrap() = Some(Ok(()));
    assert!(w.closes(), "also when closing leads to the tray");
    let update = w.reopen.borrow_mut().take().unwrap();
    assert_eq!(update.version.to_string(), "99.0.0");
}

#[test]
fn an_update_that_is_installing_is_finished_when_lodestone_ends_at_once() {
    let mut w = Window::with_update();
    w.click(UPDATE);
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    w.until("Installing Lodestone 99.0.0…");
    let updater = w.updater.clone();
    let done = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        *updater.installed.lock().unwrap() = Some(Ok(()));
    });
    eframe::App::on_exit(w.harness.state_mut());
    assert!(done.is_finished(), "it didn’t wait");
}

#[test]
fn an_update_waits_for_a_game_that_is_starting() {
    let mut w = Window::with_update();
    w.click(UPDATE);
    w.click("Play");
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    w.until("Waiting to install Lodestone 99.0.0…");
    assert!(!w.closes());
    assert_eq!(w.updater.installs.load(Ordering::SeqCst), 0);
    // Another one started while it installs also gets its time.
    w.tell([Event::Idle]);
    w.until("Installing Lodestone 99.0.0…");
    w.click("Play");
    *w.updater.installed.lock().unwrap() = Some(Ok(()));
    assert!(!w.closes());
    assert!(w.reopen.borrow().is_none());
    w.tell([Event::Idle]);
    assert!(w.reopen.borrow().is_some());
}

#[test]
fn an_update_waits_for_a_group_that_is_being_made() {
    let mut w = Window::with_update();
    w.click("Quick launch");
    w.click(UPDATE);
    w.scroll_and_click("Make a group");
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    let waiting = "Waiting to install Lodestone 99.0.0…";
    w.until(waiting);
    assert!(!w.closes() && w.sees(waiting));
    w.press(Key::Escape);
    w.until("Installing Lodestone 99.0.0…");
}

#[test]
fn an_update_waits_while_a_file_is_chosen() {
    let mut w = Window::with_update();
    w.click(UPDATE);
    let (dialog, picking) = channel();
    w.harness.state_mut().picking = Some(picking);
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    let waiting = "Waiting to install Lodestone 99.0.0…";
    w.until(waiting);
    w.harness.run_steps(3);
    assert!(!w.closes() && w.sees(waiting));
    // The chosen picture is copied first.
    w.harness.state_mut().copying_wall = true;
    drop(dialog);
    w.harness.run_steps(3);
    assert!(!w.harness.state().is_picking());
    assert!(!w.closes() && w.sees(waiting));
    w.harness.state_mut().copying_wall = false;
    w.until("Installing Lodestone 99.0.0…");
}

const WAITING: &str = "Waiting to install Lodestone 99.0.0…";

/// With an update that is there, and waits for what `busy` does.
fn held_update(busy: impl FnOnce(&mut Window)) -> Window {
    let mut w = Window::with_update();
    w.click(UPDATE);
    busy(&mut w);
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    w.until(WAITING);
    w.harness.run_steps(3);
    assert!(!w.closes() && w.sees(WAITING));
    w
}

#[test]
fn an_update_waits_for_a_shortcut_that_is_being_made() {
    let (made, making) = channel();
    let mut w = held_update(|w| w.harness.state_mut().outside.making = Some(making));
    made.send(Ok("RuneLite as Copperling".into())).unwrap();
    w.until("Installing Lodestone 99.0.0…");
    // Nor does it wait for an answer that never comes.
    let (made, making) = channel();
    let mut w = held_update(|w| w.harness.state_mut().outside.making = Some(making));
    drop(made);
    w.until("Installing Lodestone 99.0.0…");
}

#[test]
fn an_update_waits_for_a_background_that_is_loading() {
    let mut w = held_update(|w| w.harness.state_mut().wall_wanted = Some(Background::Official));
    w.harness.state_mut().wall_wanted = None;
    w.until("Installing Lodestone 99.0.0…");
}

#[test]
fn an_update_waits_for_a_game_that_is_downloaded() {
    let ahead = |state| Event::Ahead {
        client: Client::RuneScape,
        state,
    };
    for state in [State::Checking, State::Downloading(0.4)] {
        let mut w = held_update(|w| w.tell([ahead(state)]));
        w.tell([ahead(State::Paused)]);
        w.until("Installing Lodestone 99.0.0…");
    }
}

#[test]
fn a_failed_update_leaves_other_bad_news() {
    for why in [
        DownloadError::Http("offline".into()).into(),
        UpdateError::Install("no room".into()),
    ] {
        let mut w = Window::with_update();
        w.click(UPDATE);
        w.tell([Event::Error("RuneLite didn’t start".into())]);
        *w.updater.fetched.lock().unwrap() = Some(Err(why));
        w.until("Couldn’t update Lodestone");
        assert!(w.sees("RuneLite didn’t start"));
    }
}

#[test]
fn an_update_waits_while_files_are_cleared() {
    let mut w = held_update(|w| w.harness.state_mut().game_files.is_clearing = true);
    w.harness.state_mut().game_files.is_clearing = false;
    w.until("Installing Lodestone 99.0.0…");
}

#[test]
fn an_update_waits_while_a_launch_command_is_written() {
    let mut w = held_update(|w| {
        open_settings(w, "Old School");
        write(w, "RuneLite launch command", "gamemo");
    });
    // Also when it can't be used as it is.
    w.click("About");
    w.until("Installing Lodestone 99.0.0…");
}

#[test]
fn an_update_waits_until_bad_news_is_read() {
    // What was there before the click doesn't count.
    let mut w = Window::with_update();
    let game = |id| Event::GameStarted {
        character_id: "b-Lone Pine".into(),
        id,
        character: "Lone Pine".into(),
        client: "RuneLite",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    };
    w.tell([game(1), ended(1, Ending::ByItself, None)]);
    w.tell([Event::Error("The disk was full".into())]);
    w.click(UPDATE);
    assert!(!w.sees("The disk was full"));
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    w.until("Installing Lodestone 99.0.0…");

    let mut w = held_update(|w| w.tell([Event::Error("The disk is full".into())]));
    w.click("Close message");
    w.until("Installing Lodestone 99.0.0…");

    let mut w = held_update(|w| w.tell([game(1), ended(1, Ending::ByItself, None)]));
    w.click("Close message");
    w.until("Installing Lodestone 99.0.0…");
}

#[test]
fn a_screen_reader_doesnt_hear_every_percent_of_an_update() {
    let mut w = Window::with_update();
    let is_told = |w: &Window, text: &str| {
        let all = w.harness.query_all_by_label(text);
        let mut live = all.map(|node| node.accesskit_node().live());
        live.any(|live| live != Live::Off)
    };
    w.click(UPDATE);
    open_settings(&mut w, "About");
    *w.updater.received.lock().unwrap() = 0.425;
    let percent = "Downloading Lodestone 99.0.0: 42%";
    w.until(percent);
    assert!(!is_told(&w, percent));
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    let installing = "Installing Lodestone 99.0.0…";
    w.until(installing);
    assert!(is_told(&w, installing));
}

#[test]
fn an_update_can_be_cancelled_until_it_installs() {
    let mut w = Window::with_update();
    w.click(UPDATE);
    w.click("Cancel the update");
    assert!(w.sees("Lodestone 99.0.0 is available"));
    // What was still being downloaded is not used.
    *w.updater.fetched.lock().unwrap() = Some(Ok(()));
    assert!(!w.closes());
    assert_eq!(w.updater.installs.load(Ordering::SeqCst), 0);
    assert!(w.sees(UPDATE));
}

#[test]
fn a_failed_update_says_why_and_offers_what_is_left() {
    let mut w = Window::with_update();
    // The internet may come back.
    w.click(UPDATE);
    let offline = DownloadError::Http("offline".into());
    *w.updater.fetched.lock().unwrap() = Some(Err(offline.into()));
    w.until("the download failed");
    assert!(w.sees(UPDATE));
    w.click("Close message");
    for (step, why) in [
        (0, UpdateError::NotSigned),
        (1, UpdateError::Install("it was cancelled".into())),
    ] {
        let said = why.to_string();
        w.harness.state_mut().update_failed = false;
        w.harness.run_steps(2);
        w.click(UPDATE);
        if step == 0 {
            *w.updater.fetched.lock().unwrap() = Some(Err(why));
        } else {
            *w.updater.fetched.lock().unwrap() = Some(Ok(()));
            *w.updater.installed.lock().unwrap() = Some(Err(why));
        }
        w.until(&said);
        assert!(w.sees("Download the new Lodestone") && !w.sees(UPDATE));
        assert!(w.reopen.borrow().is_none());
        w.click("Close message");
    }
}
