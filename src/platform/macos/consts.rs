//! macOS names: the games' bundle and team ids, and where things are.

pub const RS3_MANIFEST_URL: &str =
    "https://jagex.akamaized.net/direct6/runescape-mac/runescape-mac.json";
pub const RS3_BUNDLE_ID: &str = "com.jagex.RuneScape";
pub const JAGEX_TEAM_ID: &str = "UG2BR73SV5";

pub const OLD_SCHOOL_MANIFEST_URL: &str =
    "https://jagex.akamaized.net/direct6/osrs-mac/osrs-mac.json";
pub const OLD_SCHOOL_BUNDLE_ID: &str = "com.jagex.osclient";

pub const RUNELITE_BUNDLE_ID: &str = "net.runelite.launcher";
pub const RUNELITE_TEAM_ID: &str = "3LYSNN53H8";

/// Bundle-relative executables.
pub const RUNELITE_EXE: &str = "Contents/MacOS/RuneLite";
/// The Java of Eclipse Temurin.
pub const JAVA_BUNDLE_ID: &str = "net.java.openjdk.jre";
pub const JAVA_TEAM_ID: &str = "JCDTMS22B4";
pub const RS3_EXE: &str = "Contents/MacOS/RuneScape";
pub const OLD_SCHOOL_EXE: &str = "Contents/MacOS/osclient";

/// Relative to `$HOME`; holds settings.json and the RS3 install.
pub const APP_SUPPORT_DIR: &str = "Library/Application Support/Lodestone";
