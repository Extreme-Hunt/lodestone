//! The game clients. The controller only knows the two traits here, so its
//! tests never start a real game or touch the network.

pub mod download;
pub mod launch;
pub mod managed;
pub mod rs3;
pub mod runelite;

use std::path::{Path, PathBuf};

use launch::{LaunchError, LaunchIdentity, Running};
use rs3::Rs3Error;
use rs3::install::InstallOutcome;

/// What the user sees while a client is made ready.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Downloading { bytes: u64 },
    Progress(f32),
    Note(String),
}

/// Starts game clients.
pub trait Launcher: Send {
    /// Installs or updates RuneLite first where Lodestone keeps its own copy.
    fn runelite(
        &self,
        app_override: Option<&Path>,
        home: &Path,
        id: &LaunchIdentity,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError>;
    fn rs3(&self, app: &Path, id: &LaunchIdentity) -> Result<Running, LaunchError>;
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
