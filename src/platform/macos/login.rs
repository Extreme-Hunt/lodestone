//! The login window's macOS side: the menu that makes ⌘V and ⌘Q work.

use std::process::Command;

use muda::{Menu, PredefinedMenuItem, Submenu};
use tao::window::Window;
use wry::{WebContext, WebView, WebViewBuilder};

pub use super::super::unix::login::{tie_to_us, watch_parent};

/// Nothing to add: launchd and the hardened runtime drop `DYLD_*` already.
pub fn configure(_helper: &mut Command) {}

/// Nothing is written to disk, so there is nothing to clean up.
pub fn remove_leftovers() {}

pub fn web_context() -> WebContext {
    WebContext::default()
}

pub fn build(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    builder.build(window)
}

/// Must stay alive as long as the window.
pub struct AppMenu(#[allow(dead_code)] Menu);

pub fn install_menu() -> Result<AppMenu, &'static str> {
    let menu = app_menu().map_err(|_| "could not build the menu")?;
    menu.init_for_nsapp();
    Ok(AppMenu(menu))
}

fn app_menu() -> Result<Menu, muda::Error> {
    // On macOS the first submenu is always the application menu, so the app
    // submenu (with Quit) must precede Edit or Edit would be swallowed.
    let app = Submenu::with_items("Lodestone", true, &[&PredefinedMenuItem::quit(None)])?;
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
        ],
    )?;
    Menu::with_items(&[&app, &edit])
}
