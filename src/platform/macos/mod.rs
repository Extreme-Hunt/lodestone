//! macOS: login keychain, code signatures, and the user's own RuneLite.app.

mod consts;
mod keychain;
mod launch;
pub mod login;
mod verify;

use std::path::PathBuf;

use super::unix::open_with;
pub use super::unix::{Family, create_file, create_private_dir, detach};
use crate::auth::consts::STORE_SERVICE;
use crate::clients::rs3::install::{FetchInstaller, HttpFetch, Layout, Part};
use crate::clients::{Launcher, Program, Rs3Installer};
use crate::store::SecretStore;

pub const STORE_MESSAGE: &str = "Lodestone couldn't read its saved logins — allow access when macOS asks, or re-add the account";
pub const LOGIN_START_MESSAGE: &str = "The sign-in window couldn't start — try again";
/// The user installs RuneLite.app and may choose which one to use.
pub const CHOOSES_RUNELITE: bool = true;
pub const RS3_ENTRY: &str = "RuneScape.app";
pub const RS3_DOWNLOAD_SIZE: &str = "~15 MB";

const RS3: Layout = Layout {
    parts: &[Part {
        name: RS3_ENTRY,
        verify: verify::verify_rs3,
    }],
    manifest_url: consts::RS3_MANIFEST_URL,
};

/// Jagex's own client, next to RuneLite.
pub const OLD_SCHOOL: Option<Program> = Some(Program {
    entry: OLD_SCHOOL_ENTRY,
    download_size: "~20 MB",
});
const OLD_SCHOOL_ENTRY: &str = "osclient.app";

const OLD_SCHOOL_LAYOUT: Layout = Layout {
    parts: &[Part {
        name: OLD_SCHOOL_ENTRY,
        verify: verify::verify_old_school,
    }],
    manifest_url: consts::OLD_SCHOOL_MANIFEST_URL,
};

#[cfg(test)]
pub const INJECTION_EXAMPLES: [&str; 3] = [
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    launch::HOME_OVERRIDE,
];

/// `name` is in upper case.
pub fn is_injection_var(name: &str) -> bool {
    name.starts_with("DYLD_") || name == launch::HOME_OVERRIDE
}

pub fn settings_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(consts::APP_SUPPORT_DIR)
}

pub fn cache_dir() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_default()
        .join("Library/Caches/Lodestone")
}

/// Opens a web or Steam address in the program the user has for it.
pub fn open_address(address: &str) -> std::io::Result<()> {
    open_with("/usr/bin/open", address)
}

/// RS3 is installed next to settings.json.
pub fn data_dir() -> PathBuf {
    settings_dir()
}

pub fn open_store() -> Box<dyn SecretStore> {
    Box::new(keychain::KeychainStore::new(STORE_SERVICE))
}

pub fn system_launcher() -> Box<dyn Launcher> {
    Box::new(launch::SystemLauncher)
}

pub fn rs3_installer() -> Box<dyn Rs3Installer> {
    Box::new(FetchInstaller {
        fetch: HttpFetch::new(),
        layout: RS3,
    })
}

pub fn old_school_installer() -> Option<Box<dyn Rs3Installer>> {
    Some(Box::new(FetchInstaller {
        fetch: HttpFetch::new(),
        layout: OLD_SCHOOL_LAYOUT,
    }))
}

/// Not asked here: RuneLite.app brings its own Java.
pub fn java_can_read(_text: &str) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads ~35 MB from Jagex's CDN"]
    fn live_installs_verify() {
        use crate::clients::rs3::install::tests::live;
        live(rs3_installer().as_ref(), &[RS3_ENTRY]);
        live(
            old_school_installer().unwrap().as_ref(),
            &[OLD_SCHOOL_ENTRY],
        );
    }
}
