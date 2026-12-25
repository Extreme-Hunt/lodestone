//! What the window shows from the web: news, maintenance notices, pictures,
//! whether the game servers work and whether there is a newer Lodestone.
//! Everything here comes from outside and counts as untrusted.

pub mod loader;
pub mod news;
pub mod notice;
pub mod pictures;
pub mod servers;
pub mod update;

use serde::{Deserialize, Serialize};

/// The game tabs.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum Game {
    #[default]
    OldSchool,
    RuneScape,
    Dragonwilds,
}

impl Game {
    pub const ALL: [Game; 3] = [Game::OldSchool, Game::RuneScape, Game::Dragonwilds];

    /// On the tab and in front of a maintenance notice.
    pub fn name(self) -> &'static str {
        match self {
            Game::OldSchool => "Old School",
            Game::RuneScape => "RuneScape",
            Game::Dragonwilds => "Dragonwilds",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Game::OldSchool => "Old School RuneScape",
            Game::RuneScape => "RuneScape",
            Game::Dragonwilds => "RuneScape Dragonwilds",
        }
    }

    pub fn news_feed(self) -> &'static str {
        match self {
            Game::OldSchool => "https://secure.runescape.com/m=news/latest_news.rss?oldschool=true",
            Game::RuneScape => "https://secure.runescape.com/m=news/latest_news.rss",
            Game::Dragonwilds => "https://store.steampowered.com/feeds/news/app/1374490",
        }
    }

    pub fn all_news(self) -> &'static str {
        match self {
            // Its news page leads to RuneScape's; the front page has the right news.
            Game::OldSchool => Game::OldSchool.website(),
            Game::RuneScape => "https://secure.runescape.com/m=news/",
            Game::Dragonwilds => "https://store.steampowered.com/news/app/1374490",
        }
    }

    /// The file that Jagex's own launcher reads.
    pub fn notice(self) -> &'static str {
        match self {
            Game::OldSchool => "https://files.publishing.production.jxp.jagex.com/osrs/osrs.json",
            Game::RuneScape => {
                "https://files.publishing.production.jxp.jagex.com/runescape/runescape.json"
            }
            Game::Dragonwilds => {
                "https://files.publishing.production.jxp.jagex.com/dragonwilds/dragonwilds.json"
            }
        }
    }

    pub fn website(self) -> &'static str {
        match self {
            Game::OldSchool => "https://oldschool.runescape.com/",
            Game::RuneScape => "https://rs.runescape.com/",
            Game::Dragonwilds => "https://dragonwilds.runescape.com/",
        }
    }
}

pub const ACCOUNT_SETTINGS: &str = "https://account.runescape.com/";
/// Steam's own link to start a game; it offers to install one that is missing.
pub const DRAGONWILDS_IN_STEAM: &str = "steam://rungameid/1374490";
