//! What the window remembers. Only the window reads and writes this file;
//! `settings.json` belongs to the worker.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::clients::Client;
use crate::clients::rs3::World;
use crate::feeds::Game;
use crate::gods::{God, GodStyle, GodWall};
use crate::graphics::{Graphics, Kind};
use crate::play_button::PlayButton;
use crate::{files, log, platform};

pub const NEWS_COUNTS: [usize; 4] = [3, 6, 9, 12];

/// How the window looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    RuneScape,
    OldSchool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    /// Only a colour, which the theme gives.
    #[default]
    Plain,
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

    pub const ALL: [Background; 11] = [
        Background::Plain,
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

/// A game to start with a character.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub client: Client,
    pub sub: String,
    pub character_id: String,
    /// Never kept: a test world is chosen where the user sees it.
    #[serde(skip)]
    pub world: World,
}

impl Start {
    /// The same character with the same client, whatever the world.
    pub fn is_same_game(&self, other: &Self) -> bool {
        self.client == other.client
            && self.sub == other.sub
            && self.character_id == other.character_id
    }
}

/// Characters that start together.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    /// One for each character.
    #[serde(deserialize_with = "those_that_fit")]
    pub starts: Vec<Start>,
}

/// A newer Lodestone may have clients that this one doesn't know. Only those
/// are lost, not the whole list.
fn those_that_fit<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    from: D,
) -> Result<Vec<T>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(from)?.into_iter();
    Ok(all
        .filter_map(|one| serde_json::from_value(one).ok())
        .collect())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub game: Game,
    /// Each tab remembers its last character.
    pub chosen: BTreeMap<Game, Chosen>,
    /// The accounts from top to bottom, once the user has moved one.
    pub account_order: Vec<String>,
    /// The characters of an account from top to bottom, once the user has moved one.
    pub character_order: BTreeMap<String, Vec<String>>,
    /// Per account, the characters that are only in the settings.
    pub hidden_characters: BTreeMap<String, BTreeSet<String>>,
    /// Only a list of characters with buttons.
    pub simple_view: bool,
    /// Each has a line in Quick launch.
    pub groups: Vec<Group>,
    pub minimise_on_launch: bool,
    /// Whether Lodestone itself can be used with a controller.
    pub controller: bool,
    /// Closing the window leaves Lodestone in the system tray.
    pub close_to_tray: bool,
    pub show_notices: bool,
    /// The clients with a button in Quick launch. `None` before the first
    /// choice: then those of Home.
    pub buttons: Option<BTreeSet<Client>>,
    /// The clients from left to right, once the user has moved one.
    pub button_order: Vec<Client>,
    pub show_dragonwilds: bool,
    /// The games whose notices are only on their own tab.
    pub not_in_simple_view: BTreeSet<Game>,
    /// The notice that the user closed. It stays closed until it changes.
    pub closed_notices: BTreeMap<Game, String>,
    pub check_for_updates: bool,
    /// Of games.
    pub updates_ahead: bool,
    /// The newer Lodestone that the user doesn't want to hear about again.
    pub closed_update: Option<String>,
    pub news_count: usize,
    pub theme: Theme,
    pub play_button: PlayButton,
    /// Whose banner hangs in the window.
    pub god: Option<God>,
    pub god_style: GodStyle,
    pub god_wall: GodWall,
    pub background: Background,
    /// The name of the picture behind `Background::Own`.
    pub own_picture: Option<String>,
    /// What starts for Old School. Up to 0.5.0 this was a yes or no for
    /// Jagex's own client, `official_old_school`.
    pub old_school_client: Client,
    /// Started instead of the official RuneLite.
    pub runelite_jar: Option<PathBuf>,
    /// What the user wants around a game, as they wrote it (`clients::wrapper`).
    pub launch_commands: BTreeMap<Client, String>,
    /// The kind of graphics card for games. `None`: the system chooses.
    pub graphics_card: Option<Kind>,
    /// Jagex's fix for RuneScape with NVIDIA on Wayland.
    pub nvidia_fix: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            game: Game::default(),
            chosen: BTreeMap::new(),
            account_order: vec![],
            character_order: BTreeMap::new(),
            hidden_characters: BTreeMap::new(),
            simple_view: false,
            groups: vec![],
            minimise_on_launch: false,
            controller: true,
            close_to_tray: false,
            show_notices: true,
            buttons: None,
            button_order: vec![],
            show_dragonwilds: true,
            not_in_simple_view: BTreeSet::new(),
            closed_notices: BTreeMap::new(),
            check_for_updates: true,
            updates_ahead: true,
            closed_update: None,
            news_count: 6,
            theme: Theme::default(),
            play_button: PlayButton::default(),
            god: None,
            god_style: GodStyle::default(),
            god_wall: GodWall::default(),
            background: Background::default(),
            own_picture: None,
            old_school_client: Client::RuneLite,
            runelite_jar: None,
            launch_commands: BTreeMap::new(),
            graphics_card: None,
            nvidia_fix: false,
        }
    }
}

impl Preferences {
    pub fn graphics(&self, client: Client) -> Graphics {
        match self.graphics_card {
            // Both set the driver.
            _ if self.nvidia_fix && client == Client::RuneScape => {
                Graphics::NvidiaFix(self.graphics_card)
            }
            Some(kind) => Graphics::Card(kind),
            None => Graphics::Any,
        }
    }

    /// What starts for a game. Dragonwilds is Steam's.
    pub fn client(&self, game: Game) -> Client {
        match game {
            Game::OldSchool => {
                let chosen = self.old_school_client;
                let fits = chosen.game() == game && chosen.exists();
                if fits { chosen } else { Client::RuneLite }
            }
            _ => Client::RuneScape,
        }
    }

    pub fn is_hidden(&self, sub: &str, character_id: &str) -> bool {
        let hidden = self.hidden_characters.get(sub);
        hidden.is_some_and(|hidden| hidden.contains(character_id))
    }

    pub fn toggle_character(&mut self, sub: &str, character_id: &str) {
        let hidden = self.hidden_characters.entry(sub.into()).or_default();
        if !hidden.remove(character_id) {
            hidden.insert(character_id.into());
        }
        if hidden.is_empty() {
            self.hidden_characters.remove(sub);
        }
    }

    /// All clients of this system, from left to right in Quick launch.
    pub fn clients_in_order(&self) -> Vec<Client> {
        let place = |client: &Client| {
            let at = self.button_order.iter().position(|c| c == client);
            at.unwrap_or(usize::MAX)
        };
        let mut all: Vec<_> = Client::ALL.into_iter().filter(|c| c.exists()).collect();
        // New ones come last.
        all.sort_by_key(place);
        all
    }

    /// Those with a button in Quick launch.
    pub fn simple_clients(&self) -> Vec<Client> {
        let mut all = self.clients_in_order();
        all.retain(|client| match &self.buttons {
            Some(chosen) => chosen.contains(client),
            None => *client == self.client(client.game()),
        });
        all
    }

    pub fn toggle_button(&mut self, client: Client) {
        let mut chosen = BTreeSet::from_iter(self.simple_clients());
        if !chosen.remove(&client) {
            chosen.insert(client);
        }
        self.buttons = Some(chosen);
    }

    /// Nothing here is worth an error at start: a file that can't be read
    /// gives the defaults, and what happened to it.
    pub fn load(path: &Path) -> (Self, Option<Lost>) {
        let found = match files::patiently(|| std::fs::read(path)) {
            Ok(bytes) => Self::parse(&bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        };
        let mut lost = None;
        let mut found = found.unwrap_or_else(|e| {
            // Says at most which character of the file is wrong.
            log::note("reading the choices of the window", &e);
            // The next choice would overwrite it.
            let kept = std::fs::rename(path, path.with_extension("json.bad"));
            lost = Some(match kept {
                Ok(()) => Lost::KeptAside,
                Err(e) => {
                    log::note("keeping the old choices", &e);
                    Lost::StillThere
                }
            });
            Self::default()
        });
        if !NEWS_COUNTS.contains(&found.news_count) {
            found.news_count = Self::default().news_count;
        }
        (found, lost)
    }

    /// Leaves out only what this version doesn't know, such as a background
    /// from a newer one.
    fn parse(json: &[u8]) -> Result<Self, Box<dyn std::error::Error>> {
        let mut fields: Map<String, Value> = serde_json::from_slice(json)?;
        if fields.get("official_old_school") == Some(&true.into()) {
            let official = serde_json::to_value(Client::OldSchool)?;
            fields.entry("old_school_client").or_insert(official);
        }
        // Up to 0.5.0, without themes, this was written without being chosen.
        if !fields.contains_key("theme") && fields.get("background") == Some(&"castle".into()) {
            fields.remove("background");
        }
        let fits = |name: &str, value: Value| {
            let alone = Map::from_iter([(name.to_owned(), value)]);
            serde_json::from_value::<Self>(alone.into()).is_ok()
        };
        fields.retain(|name, value| {
            match value {
                Value::Object(parts) => parts.retain(|part, inner| {
                    let alone = Map::from_iter([(part.clone(), inner.clone())]);
                    fits(name, alone.into())
                }),
                Value::Array(all) => all.retain(|one| fits(name, vec![one.clone()].into())),
                _ => {}
            }
            fits(name, value.clone())
        });
        Ok(serde_json::from_value(fields.into())?)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            platform::create_private_dir(dir)?;
        }
        files::replace(path, &serde_json::to_vec_pretty(self)?)
    }
}

/// A file with choices that couldn't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// Now it is `window.json.bad`.
    KeptAside,
    /// Such as when another program holds it. Saving would overwrite it.
    StillThere,
}

/// Saves on a thread of its own, so the window never waits for the disk.
pub struct Saver {
    shared: Arc<(Mutex<Saving>, Condvar)>,
}

#[derive(Default)]
struct Saving {
    /// Only the newest matters.
    next: Option<Preferences>,
    busy: bool,
    failed: bool,
    stop: bool,
}

impl Saver {
    /// `wake` is called when saving failed.
    pub fn new(path: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let shared: Arc<(Mutex<Saving>, Condvar)> = Arc::default();
        let theirs = shared.clone();
        let work = move || {
            let (saving, changed) = &*theirs;
            let lock = || saving.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                let mut now = changed
                    .wait_while(lock(), |s| s.next.is_none() && !s.stop)
                    .unwrap_or_else(PoisonError::into_inner);
                let Some(prefs) = now.next.take() else { return };
                now.busy = true;
                drop(now);
                let result = prefs.save(&path);
                if let Err(e) = &result {
                    log::note("saving a choice", e);
                }
                let mut now = lock();
                now.busy = false;
                now.failed |= result.is_err();
                drop(now);
                changed.notify_all();
                if result.is_err() {
                    wake();
                }
            }
        };
        std::thread::Builder::new()
            .name("lodestone-saver".into())
            .spawn(work)
            .expect("starting a thread");
        Self { shared }
    }

    fn lock(&self) -> MutexGuard<'_, Saving> {
        self.shared.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn save(&self, prefs: Preferences) {
        self.lock().next = Some(prefs);
        self.shared.1.notify_all();
    }

    /// Whether saving failed since the last time this was asked.
    pub fn take_failure(&self) -> bool {
        std::mem::take(&mut self.lock().failed)
    }

    /// Waits until everything is saved, or for so long.
    pub fn finish(&self, at_most: Duration) {
        let unfinished = |s: &mut Saving| s.next.is_some() || s.busy;
        drop(
            self.shared
                .1
                .wait_timeout_while(self.lock(), at_most, unfinished),
        );
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.lock().stop = true;
        self.shared.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play_button::{Look, Renewal, Speed};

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
            not_in_simple_view: [Game::RuneScape].into(),
            buttons: Some([Client::OldSchool].into()),
            button_order: vec![Client::RuneScape, Client::RuneLite],
            show_dragonwilds: false,
            theme: Theme::OldSchool,
            play_button: PlayButton {
                look: Look::WearsWithUse,
                speed: Speed::Quickly,
                renewal: Renewal::EveryMonth,
                clicks: 12,
                since: 20_819,
            },
            god: Some(God::ZarosOsrs),
            god_style: GodStyle::Full,
            god_wall: GodWall::Rough,
            close_to_tray: true,
            runelite_jar: Some("/a/b.jar".into()),
            old_school_client: Client::Hdos,
            hidden_characters: [("u1".into(), ["2".into()].into())].into(),
            launch_commands: Client::ALL.map(|c| (c, "run %command%".into())).into(),
            account_order: vec!["u2".into(), "u1".into()],
            groups: vec![Group {
                name: "Evening".into(),
                starts: vec![Start {
                    client: Client::Hdos,
                    sub: "u1".into(),
                    character_id: "2".into(),
                    world: World::Live,
                }],
            }],
            ..Default::default()
        };
        let chosen = Chosen {
            sub: "u1".into(),
            character_id: "1".into(),
        };
        p.chosen.insert(Game::OldSchool, chosen);
        p.save(&path).unwrap();
        assert_eq!(load(&path), p);
        // As 0.5.0 wrote it.
        for (old, client) in [
            (r#"{"official_old_school":true}"#, Client::OldSchool),
            (r#"{"official_old_school":false}"#, Client::RuneLite),
            (
                r#"{"official_old_school":true,"old_school_client":"hdos"}"#,
                Client::Hdos,
            ),
            // Not a client for this game, or from a newer Lodestone.
            (r#"{"old_school_client":"rune_scape"}"#, Client::RuneLite),
            (r#"{"old_school_client":"new"}"#, Client::RuneLite),
        ] {
            std::fs::write(&path, old).unwrap();
            let client = if client.exists() {
                client
            } else {
                Client::RuneLite
            };
            assert_eq!(load(&path).client(Game::OldSchool), client, "{old}");
        }
    }

    fn load(path: &Path) -> Preferences {
        Preferences::load(path).0
    }

    #[test]
    fn a_group_survives_a_client_that_isnt_known() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        let text = r#"{"groups":[7,{"name":"Evening","starts":[
            {"client":"from_the_future","sub":"u1","character_id":"1"},
            {"client":"hdos","sub":"u1","character_id":"2"}]}]}"#;
        std::fs::write(&path, text).unwrap();
        let [group] = load(&path).groups.try_into().unwrap();
        let known = Start {
            client: Client::Hdos,
            sub: "u1".into(),
            character_id: "2".into(),
            world: World::Live,
        };
        assert_eq!(
            (group.name.as_str(), group.starts),
            ("Evening", vec![known])
        );
    }

    #[test]
    fn launch_commands_from_the_version_before_still_work() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        let text = r#"{"launch_commands":{"old_school":"a %command%","rune_scape":"b %command%"}}"#;
        std::fs::write(&path, text).unwrap();
        let commands = load(&path).launch_commands;
        assert_eq!(commands[&Client::RuneLite], "a %command%");
        assert_eq!(commands[&Client::RuneScape], "b %command%");
    }

    #[test]
    fn the_castle_of_an_older_version_was_never_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        for (text, background) in [
            (r#"{"background":"castle"}"#, Background::Plain),
            (r#"{"background":"ruin"}"#, Background::Ruin),
            (
                r#"{"background":"castle","theme":"old_school"}"#,
                Background::Castle,
            ),
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(load(&path).background, background, "{text}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        // Reading a folder fails too, on every system.
        std::fs::create_dir(&path).unwrap();
        assert_eq!(load(&path), Preferences::default());
        Preferences::default().save(&path).unwrap();
        assert!(dir.path().join("window.json.bad").is_dir());
    }

    #[test]
    fn what_a_newer_version_wrote_costs_only_itself() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        let text = r#"{"background":"lava","news_count":12,"simple_view":"yes","unheard_of":1,
            "account_order":["b","a"],
            "character_order":{"a":["a2","a1"],"b":7},
            "play_button":{"look":"golden","speed":"slowly","clicks":3},
            "buttons":["runelite","newer"],"button_order":["newer","rune_scape","runelite"],
            "not_in_simple_view":["newer","dragonwilds"],
            "god":"nobody","god_style":"temple","god_wall":"glass",
            "launch_commands":{"runelite":"a %command%","newer":"b %command%"}}"#;
        std::fs::write(&path, text).unwrap();
        let expected = Preferences {
            news_count: 12,
            account_order: vec!["b".into(), "a".into()],
            character_order: [("a".into(), vec!["a2".into(), "a1".into()])].into(),
            play_button: PlayButton {
                speed: Speed::Slowly,
                clicks: 3,
                ..Default::default()
            },
            buttons: Some([Client::RuneLite].into()),
            button_order: vec![Client::RuneScape, Client::RuneLite],
            not_in_simple_view: [Game::Dragonwilds].into(),
            god_style: GodStyle::Full,
            launch_commands: [(Client::RuneLite, "a %command%".into())].into(),
            ..Default::default()
        };
        assert_eq!(load(&path), expected);
    }

    #[test]
    fn a_file_that_cannot_be_kept_aside_is_not_called_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        std::fs::write(&path, "{").unwrap();
        // A file can't take the place of a folder.
        std::fs::create_dir(dir.path().join("window.json.bad")).unwrap();
        assert_eq!(Preferences::load(&path).1, Some(Lost::StillThere));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    }

    #[test]
    fn a_damaged_file_is_kept_apart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        std::fs::write(&path, "{\"news_count\":").unwrap();
        let (prefs, lost) = Preferences::load(&path);
        assert_eq!(lost, Some(Lost::KeptAside));
        prefs.save(&path).unwrap();
        assert_eq!(Preferences::load(&path).1, None);
        let kept = std::fs::read_to_string(dir.path().join("window.json.bad")).unwrap();
        assert_eq!(kept, "{\"news_count\":");
    }

    #[test]
    fn the_newest_choice_is_saved_and_a_failure_is_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        let saver = Saver::new(path.clone(), || {});
        let long = Duration::from_secs(20);
        for n in 0..50 {
            let account_order = vec![n.to_string()];
            saver.save(Preferences {
                account_order,
                ..Default::default()
            });
        }
        saver.finish(long);
        assert_eq!(load(&path).account_order, ["49"]);
        assert!(!saver.take_failure());

        std::fs::create_dir(dir.path().join("window.json.tmp")).unwrap();
        saver.save(Preferences::default());
        saver.finish(long);
        assert!(saver.take_failure());
        assert!(!saver.take_failure());
    }

    #[test]
    fn missing_damaged_and_older_files_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        assert_eq!(load(&path), Preferences::default());
        for text in [
            "",
            "{",
            "[]",
            r#"{"game":"chess"}"#,
            r#"{"news_count":7}"#,
            "{}",
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(load(&path), Preferences::default(), "{text}");
        }
    }
}
