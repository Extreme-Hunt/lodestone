//! The game clients. The controller only knows the two traits here, so its
//! tests never start a real game or touch the network.

pub mod ahead;
pub mod download;
pub mod game_log;
pub mod hdos;
pub mod launch;
pub mod managed;
pub mod rs3;
pub mod runelite;
pub mod wrapper;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use launch::{LaunchError, LaunchIdentity, Running, Way};
use rs3::Rs3Error;
use rs3::install::InstallOutcome;

use crate::feeds::Game;
use crate::platform;

/// What the user sees while a client is made ready.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Downloading {
        bytes: u64,
    },
    Progress(f32),
    /// For something else, which the text says.
    Waiting(&'static str),
    Note(String),
}

/// What can be started from Lodestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    // 0.2.3 named it after its game.
    #[serde(rename = "runelite", alias = "old_school")]
    RuneLite,
    /// Made by others, and closed source.
    Hdos,
    /// Jagex's own client for Old School.
    #[serde(rename = "official_old_school")]
    OldSchool,
    RuneScape,
}

impl Client {
    pub const ALL: [Client; 4] = [
        Client::RuneLite,
        Client::Hdos,
        Client::OldSchool,
        Client::RuneScape,
    ];

    /// For buttons and the list of running games.
    pub fn name(self) -> &'static str {
        match self {
            Client::RuneLite => "RuneLite",
            Client::Hdos => "HDOS",
            Client::OldSchool => "Old School",
            Client::RuneScape => "RuneScape",
        }
    }

    pub fn game(self) -> Game {
        match self {
            Client::RuneLite | Client::Hdos | Client::OldSchool => Game::OldSchool,
            Client::RuneScape => Game::RuneScape,
        }
    }

    /// Jagex has no Old School client for Linux.
    pub fn exists(self) -> bool {
        self != Client::OldSchool || platform::OLD_SCHOOL.is_some()
    }
}

/// A client that Jagex offers for download.
#[derive(Debug, Clone, Copy)]
pub struct Program {
    /// The app folder or file to start.
    pub entry: &'static str,
    pub download_size: &'static str,
}

/// Which RuneLite to start, and how.
#[derive(Clone, Copy)]
pub struct RuneLite<'a> {
    /// The user's own choice of RuneLite.app, on macOS.
    pub app: Option<&'a Path>,
    /// The user's own jar, where Lodestone keeps its own copy. Nothing can
    /// check it.
    pub jar: Option<&'a Path>,
    pub home: &'a Path,
    pub way: Way<'a>,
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
    /// Gets HDOS's launcher and a Java first. `home` is the user's own home
    /// folder.
    fn hdos(
        &self,
        home: &Path,
        id: &LaunchIdentity,
        way: Way,
        tell: &dyn Fn(Step),
    ) -> Result<Running, LaunchError>;
    /// Removes logins for HDOS that an earlier Lodestone left, in the
    /// background.
    fn clear_leftovers(&self, _home: &Path) {}
    fn rs3(&self, app: &Path, id: &LaunchIdentity, way: Way) -> Result<Running, LaunchError>;
    /// Jagex's own client for Old School.
    fn old_school(&self, app: &Path, id: &LaunchIdentity, way: Way)
    -> Result<Running, LaunchError>;
    /// Where `runelite` would launch from, for display in Settings.
    fn find_runelite(&self, app_override: Option<&Path>) -> Option<PathBuf>;
    /// Removes what was made for characters that aren't there any more.
    fn keep_copies_of(&self, _character_ids: &[String]) {}
    /// Gets a newer RuneLite without starting it, where Lodestone keeps its
    /// own copy. It looks at most once a day, unless it is told to look `now`.
    fn update_runelite(&self, _now: bool, _tell: &dyn Fn(Step)) -> Result<(), LaunchError> {
        Ok(())
    }
    /// The version of Lodestone's own copy, if there is one.
    fn runelite_version(&self) -> Option<String> {
        None
    }
}

/// Installs or updates one of Jagex's own clients.
pub trait Rs3Installer: Send {
    fn ensure(
        &self,
        dir: &Path,
        installed_id: Option<&str>,
        progress: &dyn Fn(f32),
    ) -> Result<InstallOutcome, Rs3Error>;
}
