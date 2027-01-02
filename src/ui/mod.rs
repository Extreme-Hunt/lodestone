//! The launcher window. `run` wires the real dependencies into the controller
//! and opens the eframe window.

mod account;
mod app;
mod banner;
mod game_files;
mod gods;
mod graphics;
mod groups;
mod makeover;
mod messages;
mod news;
mod order;
mod outside;
mod pad;
mod play_panel;
mod ready;
mod running;
mod settings;
mod simple;
mod status;
mod steam;
mod stray;
mod surface;
mod theme;
mod top_bar;
mod updating;
mod wear;
mod what_happened;
mod widgets;
#[cfg(test)]
mod window_tests;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::auth::api::{Endpoints, HttpAuthApi};
use crate::auth::idtoken::HttpJwks;
use crate::clients::ahead::Stopper;
use crate::clients::download::HttpWeb;
use crate::clients::game_log::Logs;
use crate::controller::{self, Deps};
use crate::feeds::loader::{Loader, Sources};
use crate::feeds::servers;
use crate::gamepad::Gamepads;
use crate::instance;
use crate::ipc::{self, HelperResponse};
use crate::log;
use crate::platform;
use crate::preferences::Preferences;
use crate::settings::Settings;
use crate::shortcut::Wish;
use crate::steam::Steam;
use crate::update::{self, SignedUpdater, Updater};

fn real_deps(logs: Logs, stopper: Stopper, keep_ready: bool) -> Deps {
    // Looked up now: on Linux it can't be found any more after an update
    // replaced the program while it runs.
    let exe = std::env::current_exe();
    Deps {
        store: platform::open_store(),
        api: Box::new(HttpAuthApi::new(crate::http::agent(), Endpoints::jagex())),
        jwks: Box::new(HttpJwks::new()),
        rs3: platform::rs3_installer(&stopper),
        old_school: platform::old_school_installer(&stopper),
        launcher: platform::system_launcher(&stopper),
        helper: Box::new(move |req| match &exe {
            Ok(exe) => {
                let response = ipc::run_helper_process(exe, req);
                platform::login::remove_leftovers();
                response
            }
            Err(_) => HelperResponse::Failed {
                reason: "could not locate Lodestone's own executable".into(),
            },
        }),
        settings_path: Settings::default_path(),
        rs3_dir: platform::data_dir(),
        home: platform::games_home(),
        logs,
        now: Box::new(crate::clients::managed::now),
        stopper,
        keep_ready,
        quiet: Duration::from_secs(3),
    }
}

/// How long a shortcut tries to reach a Lodestone that is just opening.
const PATIENCE: Duration = Duration::from_secs(10);

/// Opens the window and returns when it is closed. `wish` starts at once.
pub fn run(wish: Option<Wish>) {
    let dir = platform::settings_dir();
    log::start(&dir);
    let claimed = match &wish {
        Some(wish) => claim_or_pass_on(&dir, wish),
        None => claim(&dir),
    };
    let Some(instance) = claimed else { return };
    platform::login::remove_leftovers();
    let preferences = platform::settings_dir().join("window.json");
    let (prefs, lost_prefs) = Preferences::load(&preferences);
    let size = if prefs.simple_view {
        app::SIMPLE_SIZE
    } else {
        app::START_SIZE
    };
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([720.0, 560.0]);
    // Looked up now, like in `real_deps`.
    let exe = std::env::current_exe().unwrap_or_default();
    let worker = app::SharedFinish::default();
    let reopen = app::Reopen::default();
    let stopper = Stopper::default();
    let logs = Logs::new(
        platform::settings_dir().join("logs"),
        &platform::games_home(),
    );
    open_window(viewport, |cc| {
        let wake = || {
            let ctx = cc.egui_ctx.clone();
            move || ctx.request_repaint()
        };
        let (commands, events, finish) = controller::spawn(
            real_deps(logs.clone(), stopper.clone(), prefs.updates_ahead),
            wake(),
        );
        worker.replace(Some(finish));
        let parts = app::Parts {
            commands,
            events,
            loader: Loader::new(sources(logs.clone(), &exe), wake()),
            logs: logs.dir().to_owned(),
            preferences,
            prefs,
            lost_prefs,
            finish: worker.clone(),
            stopper,
            open_address: Arc::new(platform::open_address),
            today: Box::new(platform::local_day),
            less_motion: less_motion(),
            has_graphics: platform::HAS_GRAPHICS,
            startup: platform::startup(&exe),
            wish,
            shortcuts: shortcuts(&exe),
            tray: platform::tray(&platform::settings_dir(), wake()),
            gamepad: Box::new(Gamepads::new(wake())),
            updater: updater(&exe),
            updated_by_system: platform::is_updated_by_system(),
            reopen: reopen.clone(),
            updated: update::take_note(&platform::settings_dir()),
        };
        Box::new(app::LodestoneApp::new(&cc.egui_ctx, parts))
    });
    if let Some(worker) = worker.take() {
        worker.wait(app::FINISHING);
    }
    if let Some(update) = reopen.take() {
        update::leave_note(&dir, &update.version.to_string(), None);
        // The new one is the only one then.
        drop(instance);
        if let Err(e) = platform::update::reopen(&exe, &update) {
            log::note("opening Lodestone after an update", &e);
            // Better the old one than none.
            let why = "it couldn’t be started".to_owned();
            update::leave_note(&dir, &update.version.to_string(), Some(why));
            let _ = std::process::Command::new(&exe).spawn();
        }
    }
}

/// `None` when the Lodestone that is open starts the game.
fn claim_or_pass_on(dir: &Path, wish: &Wish) -> Option<instance::Instance> {
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        let claimed = instance::claim(dir);
        if claimed.is_some() || platform::summon(dir, Some(wish)) {
            return claimed;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    show_already_open(true);
    None
}

/// `None` when another Lodestone is open.
fn claim(dir: &Path) -> Option<instance::Instance> {
    instance::claim(dir).or_else(|| {
        if platform::summon(dir, None) {
            return None;
        }
        // Where the other one would have answered, it is just closing.
        let claimed = platform::HAS_TRAY
            .then(|| instance::claim_within(dir, app::FINISHING + Duration::from_secs(1)))
            .flatten();
        if claimed.is_none() {
            show_already_open(false);
        }
        claimed
    })
}

/// Whether the system is set to show less movement. On Linux the answer can
/// take a while, and the window doesn't wait for it.
fn less_motion() -> Arc<AtomicBool> {
    let answer: Arc<AtomicBool> = Arc::default();
    let theirs = answer.clone();
    std::thread::spawn(move || theirs.store(platform::wants_less_motion(), Ordering::Relaxed));
    answer
}

/// `exe` is this program.
fn updater(exe: &Path) -> Option<std::sync::Arc<dyn Updater>> {
    let way = update::IS_PACKAGED.then(|| platform::update::way(exe))??;
    let dir = platform::cache_dir().join("update");
    // What is still in use goes the next time.
    let _ = platform::update::clear(&dir);
    Some(std::sync::Arc::new(SignedUpdater {
        web: Box::new(HttpWeb::new()),
        way,
        dir,
    }))
}

/// `exe` is this program.
fn sources(logs: Logs, exe: &Path) -> Sources {
    let opened = platform::opened_file(exe);
    Sources {
        web: Box::new(HttpWeb::without_redirects()),
        answers: Box::new(servers::answers),
        cache: platform::cache_dir().join("news"),
        walls: platform::settings_dir().join("backgrounds"),
        failing: Default::default(),
        logs,
        game_files: platform::jagex_dir().join("RuneScape"),
        has_rs3_open: Box::new(platform::has_rs3_open),
        steam: Steam {
            folders: match opened {
                Some(_) => platform::steam_folders(),
                None => vec![],
            },
            exe: opened.unwrap_or_default(),
            options: platform::opened_with(exe),
            settings: platform::settings_dir(),
            is_open: Box::new(platform::is_steam_open),
        },
        graphics: Box::new(crate::graphics::look),
    }
}

fn shortcuts(exe: &Path) -> Option<Arc<outside::MakeShortcut>> {
    let exe = exe.to_owned();
    platform::has_shortcuts().then(|| -> Arc<outside::MakeShortcut> {
        Arc::new(move |name, wish| platform::make_shortcut(&exe, name, wish))
    })
}

fn show_already_open(is_shortcut: bool) {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(app::AlreadyOpen::SIZE)
        .with_resizable(false)
        .with_maximize_button(false);
    open_window(viewport, |cc| {
        Box::new(app::AlreadyOpen::new(cc, is_shortcut))
    });
}

fn open_window(
    viewport: egui::ViewportBuilder,
    make: impl FnOnce(&eframe::CreationContext<'_>) -> Box<dyn eframe::App>,
) {
    // The app id ties the window to its menu entry and icon on Wayland.
    let mut viewport = viewport
        .with_title("Lodestone")
        .with_app_id(platform::app_id());
    // eframe sets the Dock icon at runtime and falls back to its own default icon,
    // which would hide the bundle's AppIcon.icns; give it ours instead.
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native("Lodestone", options, Box::new(|cc| Ok(make(cc))));
    if let Err(e) = result {
        crate::log::note("opening the window", &e);
        let text = format!("Lodestone could not open its window: {e}");
        eprintln!("lodestone: {text}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Lodestone")
            .set_description(text)
            .show();
        std::process::exit(1);
    }
}

/// The app icon (512 px PNG generated by scripts/make-icon.sh), embedded in the binary.
pub(crate) const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon/AppIcon.png");

/// Decodes the embedded app icon; `None` (keep the bundle icon) if it can't be read.
pub(crate) fn app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(APP_ICON_PNG).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_app_icon_decodes_at_512px() {
        let icon = super::app_icon().expect("embedded AppIcon.png must decode");
        assert_eq!((icon.width, icon.height), (512, 512));
        assert_eq!(icon.rgba.len(), 512 * 512 * 4);
    }
}
