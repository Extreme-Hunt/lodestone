pub mod accounts;
pub mod auth;
pub mod clients;
pub mod controller;
pub mod feeds;
pub mod files;
pub mod gamepad;
pub mod gods;
pub mod graphics;
pub mod helper;
pub mod http;
pub mod instance;
pub mod ipc;
pub mod log;
pub mod platform;
pub mod play_button;
pub mod preferences;
pub mod secret;
pub mod settings;
pub mod shortcut;
pub mod startup;
pub mod steam;
pub mod store;
pub mod tray;
pub mod ui;
pub mod update;
pub mod verify;

/// `LODESTONE_DEBUG=1` turns on host-only diagnostics on stderr (never URLs,
/// tokens or other secrets).
pub fn debug_enabled() -> bool {
    std::env::var_os("LODESTONE_DEBUG").is_some_and(|v| v == "1")
}

/// Lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
