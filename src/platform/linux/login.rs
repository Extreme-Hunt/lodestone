//! The login window's Linux side: WebKitGTK in tao's GTK window.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

use tao::platform::unix::WindowExtUnix;
use tao::window::Window;
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtUnix};

pub use super::super::unix::login::{tie_to_us, watch_parent};
use super::appdir;

/// Variables that load code into the login page's process or open a debugger
/// to it.
fn is_browser_var(name: &str) -> bool {
    name.starts_with("WEBKIT_INSPECTOR")
        || matches!(
            name,
            "GTK_MODULES" | "LD_PRELOAD" | "LD_AUDIT" | "LD_LIBRARY_PATH"
        )
}

pub fn configure(helper: &mut Command) {
    remove_browser_vars(helper, std::env::vars_os().map(|(name, _)| name));
    let exe = PathBuf::from(helper.get_program());
    if let Some(root) = appdir::libraries(&exe) {
        appdir::configure(helper, root);
    }
}

fn remove_browser_vars(helper: &mut Command, names: impl Iterator<Item = OsString>) {
    for name in names {
        if name.to_str().is_some_and(is_browser_var) {
            helper.env_remove(name);
        }
    }
}

/// Private mode writes nothing to disk, so there is nothing to clean up.
pub fn remove_leftovers() {}

pub fn web_context() -> WebContext {
    WebContext::default()
}

/// Inside GTK's own layout, which works on X11 and Wayland alike.
pub fn build(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    let area = window
        .default_vbox()
        .ok_or(wry::Error::UnsupportedWindowHandle)?;
    builder.build_gtk(area)
}

/// Copy and paste work in WebKitGTK without a menu.
pub struct NoMenu;

pub fn install_menu() -> Result<NoMenu, &'static str> {
    Ok(NoMenu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_vars_are_removed_from_the_helper() {
        let remove = [
            "WEBKIT_INSPECTOR_SERVER",
            "WEBKIT_INSPECTOR_HTTP_SERVER",
            "GTK_MODULES",
            "LD_PRELOAD",
            "LD_AUDIT",
            "LD_LIBRARY_PATH",
        ];
        let names = remove.into_iter().chain(["PATH", "WAYLAND_DISPLAY"]);
        let mut helper = Command::new("x");
        remove_browser_vars(&mut helper, names.map(OsString::from));
        let mut removed: Vec<_> = helper.get_envs().map(|(name, _)| name).collect();
        let mut expected = remove.to_vec();
        removed.sort();
        expected.sort();
        assert_eq!(removed, expected);
    }
}
