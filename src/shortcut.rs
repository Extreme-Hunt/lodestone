//! Starting a game from outside the window: a shortcut, or the menu of
//! Lodestone's icon.

use std::ffi::OsString;

use serde::Deserialize;
use serde::de::IntoDeserializer;
use serde::de::value::{Error, StrDeserializer};

use crate::clients::Client;

/// In front of what a shortcut asks.
pub const START: &str = "--start";
/// Jagex's are numbers. Longer or with other signs, it isn't one, and it would
/// have to be quoted in a shortcut.
const LONGEST_ID: usize = 64;

/// A game to start. It names no account: that is looked up.
#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    client: Client,
    character_id: String,
}

impl Wish {
    pub fn new(client: Client, character_id: &str) -> Option<Self> {
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
        let fits = (1..=LONGEST_ID).contains(&character_id.len());
        (fits && character_id.bytes().all(is_plain)).then(|| Self {
            client,
            character_id: character_id.to_owned(),
        })
    }

    pub fn client(&self) -> Client {
        self.client
    }

    pub fn character_id(&self) -> &str {
        &self.character_id
    }

    /// Two words without anything to quote.
    pub fn words(&self) -> String {
        let client = serde_json::to_value(self.client).ok();
        let client = client.as_ref().and_then(|name| name.as_str());
        format!("{} {}", client.unwrap_or_default(), self.character_id)
    }

    pub fn from_words(words: &str) -> Option<Self> {
        let (client, character_id) = words.trim_end().split_once(' ')?;
        let client: StrDeserializer<'_, Error> = client.into_deserializer();
        Self::new(Client::deserialize(client).ok()?, character_id)
    }

    /// What this Lodestone was started for.
    pub fn from_args(args: &[OsString]) -> Option<Self> {
        let [start, client, character_id] = args else {
            return None;
        };
        let words = format!("{} {}", client.to_str()?, character_id.to_str()?);
        (start == START).then(|| Self::from_words(&words))?
    }
}

/// What a shortcut is called, as the name of a file on every system.
pub fn title(character: &str, client: Client) -> String {
    let forbidden = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let plain: String = character
        .chars()
        .map(|c| if forbidden(c) { ' ' } else { c })
        .collect();
    // A dot in front would hide it.
    let plain = plain.trim_matches(|c: char| c == '.' || c.is_whitespace());
    format!("{plain} ({})", client.name()).trim_start().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(all: &[&str]) -> Option<Wish> {
        Wish::from_args(&all.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn every_client_can_be_asked_for() {
        for client in Client::ALL {
            let wish = Wish::new(client, "123456").unwrap();
            assert_eq!(Wish::from_words(&wish.words()), Some(wish.clone()));
            let words = format!("{START} {}", wish.words());
            let words: Vec<_> = words.split(' ').collect();
            assert_eq!(args(&words), Some(wish));
        }
    }

    #[test]
    fn a_title_is_the_name_of_a_file() {
        let title = |name| title(name, Client::RuneLite);
        assert_eq!(title("Lone Pine"), "Lone Pine (RuneLite)");
        assert_eq!(title("../a:b"), "a b (RuneLite)");
        assert_eq!(title(""), "(RuneLite)");
    }

    #[test]
    fn anything_else_is_no_wish() {
        for wrong in [
            &[][..],
            &["--start"],
            &["--start", "runelite"],
            &["--start", "runelite", ""],
            &["--start", "runelite", "1\n2"],
            &["--start", "runelite", "\"; rm"],
            &["--start", "something", "1"],
            &["--other", "runelite", "1"],
            &["--start", "runelite", "1", "2"],
        ] {
            assert_eq!(args(wrong), None, "{wrong:?}");
        }
        assert!(Wish::new(Client::Hdos, &"1".repeat(65)).is_none());
    }
}
