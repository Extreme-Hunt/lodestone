//! Lodestone in a Flatpak: a sandbox with its own folders for settings and
//! data, and with a home folder that can be a new one at every start.

use std::path::{Path, PathBuf};

/// The name that the Flatpak has on this system, if this is one.
pub fn id() -> Option<String> {
    let inside = Path::new("/.flatpak-info").exists();
    std::env::var("FLATPAK_ID").ok().filter(|_| inside)
}

/// For what the games keep in the home folder. This one stays.
pub fn games_home() -> PathBuf {
    super::data_dir().with_file_name("home")
}

/// Where RuneScape unpacks itself. The sandbox has a `/tmp` of its own, which
/// goes away with the last program in it. In a folder that stays, a Lodestone
/// that is opened later can't see that a game still uses it.
pub fn unpack_in() -> PathBuf {
    std::env::temp_dir()
}
