//! The game clients. The controller only knows the two traits here, so its
//! tests never start a real game or touch the network.

pub mod download;
pub mod launch;
pub mod managed;
pub mod rs3;
pub mod runelite;
pub mod wrapper;

use std::path::{Path, PathBuf};

use launch::{LaunchError, LaunchIdentity, Running};
use rs3::Rs3Error;
use rs3::install::InstallOutcome;
use wrapper::Wrapper;

/// What the user sees while a client is made ready.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Downloading { bytes: u64 },
    Progress(f32),
    Note(String),
}

/// Which RuneLite to start, and how.
#[derive(Debug, Clone, Copy)]
pub struct RuneLite<'a> {
    /// The user's own choice of RuneLite.app, on macOS.
    pub app: Option<&'a Path>,
    /// The user's own jar, where Lodestone keeps its own copy. Nothing can
    /// check it.
    pub jar: Option<&'a Path>,
    pub home: &'a Path,
    pub wrapper: &'a Wrapper,
}

/// Starts game clients.
pub trait Launcher: Send {
    /// Installs or updates RuneLite first where Lodestone keeps its own copy.
    fn runelite(
        &self,
        which: RuneLite,
        id: &LaunchIdentity,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError>;
    /// Opens the window with the official RuneLite's own launch options, which
    /// it keeps in `home`. Nobody is logged in for that.
    fn configure_runelite(
        &self,
        app_override: Option<&Path>,
        home: &Path,
        tell: &dyn Fn(Step),
    ) -> Result<(), LaunchError>;
    fn rs3(
        &self,
        app: &Path,
        id: &LaunchIdentity,
        wrapper: &Wrapper,
    ) -> Result<Running, LaunchError>;
    /// Where `runelite` would launch from, for display in Settings.
    fn find_runelite(&self, app_override: Option<&Path>) -> Option<PathBuf>;
    /// The version of Lodestone's own copy, if there is one.
    fn runelite_version(&self) -> Option<String> {
        None
    }
}

/// Installs or updates RS3.
pub trait Rs3Installer: Send {
    fn ensure(
        &self,
        dir: &Path,
        installed_id: Option<&str>,
        progress: &dyn Fn(f32),
    ) -> Result<InstallOutcome, Rs3Error>;
}
