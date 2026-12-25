//! What the window remembers. Only the window reads and writes this file;
//! `settings.json` belongs to the worker.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::clients::Client;
use crate::feeds::Game;
use crate::{files, platform};

pub const NEWS_COUNTS: [usize; 4] = [3, 6, 9, 12];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    #[default]
    Castle,
    Ruin,
    GreenRuin,
    TealRuin,
    BlueRuin,
    PurpleRuin,
    PinkRuin,
    Official,
    OfficialTorches,
    Own,
}

impl Background {
    /// Jagex's own artwork, which Lodestone only loads from their website.
    pub fn is_official(self) -> bool {
        matches!(self, Background::Official | Background::OfficialTorches)
    }

    pub const ALL: [Background; 10] = [
        Background::Castle,
        Background::Ruin,
        Background::GreenRuin,
        Background::TealRuin,
        Background::BlueRuin,
        Background::PurpleRuin,
        Background::PinkRuin,
        Background::Official,
        Background::OfficialTorches,
        Background::Own,
    ];
}

/// One character of one account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    pub sub: String,
    pub character_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub game: Game,
    /// Each tab remembers its last character.
    pub chosen: BTreeMap<Game, Chosen>,
    /// The accounts from top to bottom, once the user has moved one.
    pub account_order: Vec<String>,
    /// Only a list of characters with buttons.
    pub simple_view: bool,
    pub minimise_on_launch: bool,
    /// Closing the window leaves Lodestone in the system tray.
    pub close_to_tray: bool,
    pub show_notices: bool,
    /// The notice that the user closed. It stays closed until it changes.
    pub closed_notices: BTreeMap<Game, String>,
    pub check_for_updates: bool,
    /// The newer Lodestone that the user doesn't want to hear about again.
    pub closed_update: Option<String>,
    pub news_count: usize,
    pub background: Background,
    /// The name of the picture behind `Background::Own`.
    pub own_picture: Option<String>,
    /// Jagex's own client for Old School, instead of RuneLite.
    pub official_old_school: bool,
    /// Started instead of the official RuneLite.
    pub runelite_jar: Option<PathBuf>,
    /// What the user wants around a game, as they wrote it (`clients::wrapper`).
    pub launch_commands: BTreeMap<Client, String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            game: Game::default(),
            chosen: BTreeMap::new(),
            account_order: vec![],
            simple_view: false,
            minimise_on_launch: false,
            close_to_tray: false,
            show_notices: true,
            closed_notices: BTreeMap::new(),
            check_for_updates: true,
            closed_update: None,
            news_count: 6,
            background: Background::default(),
            own_picture: None,
            official_old_school: false,
            runelite_jar: None,
            launch_commands: BTreeMap::new(),
        }
    }
}

impl Preferences {
    /// What starts for a game. Dragonwilds is Steam's.
    pub fn client(&self, game: Game) -> Client {
        match game {
            Game::OldSchool if self.official_old_school && platform::OLD_SCHOOL.is_some() => {
                Client::OldSchool
            }
            Game::OldSchool => Client::RuneLite,
            _ => Client::RuneScape,
        }
    }

    /// Nothing here is worth an error at start: a file that can't be read
    /// gives the defaults.
    pub fn load(path: &Path) -> Self {
        let mut found: Self = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if !NEWS_COUNTS.contains(&found.news_count) {
            found.news_count = Self::default().news_count;
        }
        found
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            platform::create_private_dir(dir)?;
        }
        files::replace(path, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_as_it_was_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/window.json");
        let mut p = Preferences {
            game: Game::RuneScape,
            news_count: 12,
            background: Background::Own,
            own_picture: Some("a.png".into()),
            show_notices: false,
            close_to_tray: true,
            runelite_jar: Some("/a/b.jar".into()),
            official_old_school: true,
            launch_commands: Client::ALL.map(|c| (c, "run %command%".into())).into(),
            account_order: vec!["u2".into(), "u1".into()],
            ..Default::default()
        };
        let chosen = Chosen {
            sub: "u1".into(),
            character_id: "1".into(),
        };
        p.chosen.insert(Game::OldSchool, chosen);
        p.save(&path).unwrap();
        assert_eq!(Preferences::load(&path), p);
    }

    #[test]
    fn launch_commands_from_the_version_before_still_work() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        let text = r#"{"launch_commands":{"old_school":"a %command%","rune_scape":"b %command%"}}"#;
        std::fs::write(&path, text).unwrap();
        let commands = Preferences::load(&path).launch_commands;
        assert_eq!(commands[&Client::RuneLite], "a %command%");
        assert_eq!(commands[&Client::RuneScape], "b %command%");
    }

    #[test]
    fn missing_damaged_and_older_files_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        assert_eq!(Preferences::load(&path), Preferences::default());
        for text in [
            "",
            "{",
            "[]",
            r#"{"game":"chess"}"#,
            r#"{"news_count":7}"#,
            "{}",
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(Preferences::load(&path), Preferences::default(), "{text}");
        }
    }
}
