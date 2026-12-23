//! Jagex's maintenance notices, one small file per game.

use serde::Deserialize;

pub const MAX_BYTES: u64 = 64 * 1024;
const MAX_MESSAGE: usize = 400;

/// What Jagex says about one game right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    pub message: Option<String>,
    /// Jagex's own launcher doesn't let you play now.
    pub offline: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    #[serde(default)]
    play_disabled: bool,
    psa_enabled: bool,
    #[serde(default)]
    psa_message: String,
}

pub fn parse(bytes: &[u8]) -> Option<Notice> {
    let file: File = serde_json::from_slice(bytes).ok()?;
    // Without the loudspeaker picture in front and in one line.
    let words: Vec<&str> = file.psa_message.split_whitespace().collect();
    let message: String = words
        .join(" ")
        .trim_start_matches(|c: char| !c.is_alphanumeric() && !c.is_ascii_punctuation())
        .chars()
        .take(MAX_MESSAGE)
        .collect();
    Some(Notice {
        message: (file.psa_enabled && !message.is_empty()).then_some(message),
        offline: file.play_disabled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(message: Option<&str>, offline: bool) -> Option<Notice> {
        Some(Notice {
            message: message.map(str::to_owned),
            offline,
        })
    }

    #[test]
    fn only_a_switched_on_message_counts() {
        let on = r#"{"playDisabled":true,"psaEnabled":true,"psaMessage":"📢  9.00 am UTC: Offline ~30 mins. ","banner":{}}"#;
        assert_eq!(
            parse(on.as_bytes()),
            notice(Some("9.00 am UTC: Offline ~30 mins."), true)
        );
        let off = r#"{"playDisabled":false,"psaEnabled":false,"psaMessage":"old"}"#;
        assert_eq!(parse(off.as_bytes()), notice(None, false));
        let empty = r#"{"psaEnabled":true,"psaMessage":" 📢 "}"#;
        assert_eq!(parse(empty.as_bytes()), notice(None, false));
    }

    #[test]
    fn rubbish_is_refused_and_long_text_is_cut() {
        for bytes in [&b""[..], b"[]", b"{}", b"<Error/>"] {
            assert_eq!(parse(bytes), None);
        }
        let long = format!(
            r#"{{"psaEnabled":true,"psaMessage":"{}"}}"#,
            "é".repeat(9000)
        );
        let message = parse(long.as_bytes()).unwrap().message.unwrap();
        assert_eq!(message.chars().count(), MAX_MESSAGE);
    }
}
