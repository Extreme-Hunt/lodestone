//! macOS names: the games' bundle and team ids, and where things are.

pub const RS3_MANIFEST_URL: &str =
    "https://jagex.akamaized.net/direct6/runescape-mac/runescape-mac.json";
pub const RS3_BUNDLE_ID: &str = "com.jagex.RuneScape";
pub const RS3_TEAM_ID: &str = "UG2BR73SV5";

pub const RUNELITE_BUNDLE_ID: &str = "net.runelite.launcher";
pub const RUNELITE_TEAM_ID: &str = "3LYSNN53H8";

/// Bundle-relative executables.
pub const RUNELITE_EXE: &str = "Contents/MacOS/RuneLite";
pub const RS3_EXE: &str = "Contents/MacOS/RuneScape";

/// Relative to `$HOME`; holds settings.json and the RS3 install.
pub const APP_SUPPORT_DIR: &str = "Library/Application Support/Lodestone";
