//! Jagex's maintenance notices, one small file per game.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

pub const MAX_BYTES: u64 = 64 * 1024;
const MAX_MESSAGE: usize = 400;
const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
/// How long after its time a notice still matters: work can run late.
const AFTERWARDS: u64 = 2 * HOUR;

/// What Jagex says about one game right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    pub message: Option<String>,
    /// When the message is about something that is over. Jagex can leave it
    /// on for the rest of the day.
    pub until: Option<SystemTime>,
    /// Jagex's own launcher doesn't let you play now.
    pub offline: bool,
}

impl Notice {
    /// Whether something with a time is still to come or going on.
    pub fn is_announcement(&self, now: SystemTime) -> bool {
        self.message.is_some() && self.until.is_some_and(|until| now < until)
    }

    /// What to show at `now`, if anything.
    pub fn text(&self, now: SystemTime) -> Option<&str> {
        if self.offline {
            let unexplained = "Jagex has taken this game offline for now.";
            return Some(self.message.as_deref().unwrap_or(unexplained));
        }
        let is_over = self.until.is_some_and(|until| until <= now);
        self.message.as_deref().filter(|_| !is_over)
    }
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

/// `written` is the Last-Modified header of the file.
pub fn parse(bytes: &[u8], written: Option<&str>) -> Option<Notice> {
    let file: File = serde_json::from_slice(bytes).ok()?;
    // Without the loudspeaker picture in front and in one line.
    let words: Vec<&str> = file.psa_message.split_whitespace().collect();
    let message: String = words
        .join(" ")
        .trim_start_matches(|c: char| !c.is_alphanumeric() && !c.is_ascii_punctuation())
        .chars()
        .take(MAX_MESSAGE)
        .collect();
    let written = written.and_then(|date| httpdate::parse_http_date(date).ok());
    Some(Notice {
        until: written.and_then(|written| end(&message, written)),
        message: (file.psa_enabled && !message.is_empty()).then_some(message),
        offline: file.play_disabled,
    })
}

/// When a message like "a quick reboot today at 11:30 UTC" is over, if it was
/// written at `written`. `None` when the text isn't clear: then it stays for as
/// long as Jagex leaves it on.
fn end(message: &str, written: SystemTime) -> Option<SystemTime> {
    const OTHER_DAYS: [&str; 38] = [
        "mon",
        "monday",
        "tue",
        "tuesday",
        "wed",
        "wednesday",
        "thu",
        "thursday",
        "fri",
        "friday",
        "sat",
        "saturday",
        "sun",
        "sunday",
        "jan",
        "january",
        "feb",
        "february",
        "mar",
        "march",
        "apr",
        "april",
        "may",
        "jun",
        "june",
        "jul",
        "july",
        "aug",
        "august",
        "sep",
        "september",
        "oct",
        "october",
        "nov",
        "november",
        "dec",
        "december",
        "week",
    ];
    let words: Vec<String> = message
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    let has = |word: &str| words.iter().any(|w| w == word);
    let other_day = words
        .iter()
        .any(|w| OTHER_DAYS.contains(&w.as_str()) || w.contains('/'));
    if has("tomorrow") || (other_day && !has("today")) {
        return None;
    }
    if !words
        .iter()
        .any(|w| w.ends_with("utc") || w.ends_with("gmt"))
    {
        return None;
    }
    let mut time = None;
    let mut lasts = 0;
    for (i, word) in words.iter().enumerate() {
        let next = words.get(i + 1).map_or("", String::as_str);
        // The last time counts, as in "from 9:00 to 11:30 UTC".
        time = time.max(clock(word, next));
        if ["hour", "hours", "hr", "hrs"].contains(&word.as_str()) {
            let count = match words.get(i.checked_sub(1)?)?.as_str() {
                "an" | "one" => 1,
                number => number.parse::<u64>().ok().filter(|n| *n <= 24)?,
            };
            lasts = lasts.max(count * HOUR);
        }
    }
    let written = written.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let end = written - written % DAY + time? + lasts + AFTERWARDS;
    Some(UNIX_EPOCH + Duration::from_secs(end))
}

/// Seconds since midnight for "11:30", "9.00" before "am", "9am" and "11:30utc".
fn clock(word: &str, next: &str) -> Option<u64> {
    let word = word.trim_end_matches("utc").trim_end_matches("gmt");
    let half = ["am", "pm"]
        .into_iter()
        .find(|half| word.ends_with(half) || next == *half);
    let digits = word.trim_end_matches("am").trim_end_matches("pm");
    // The end of "11:00-11:30".
    let digits = digits.rsplit(['-', '–']).next()?;
    let (hour, minute) = match digits.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (hour, minute),
        None if half.is_some() => (digits, "0"),
        _ => return None,
    };
    let hour: u64 = hour.parse().ok()?;
    let minute: u64 = minute.parse().ok().filter(|m| *m < 60)?;
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some("pm") => hour % 12 + 12,
        Some(_) => hour % 12,
        None => Some(hour).filter(|h| *h < 24)?,
    };
    Some(hour * HOUR + minute * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITTEN: &str = "Wed, 23 Dec 2026 10:00:58 GMT";

    /// Hours and minutes after the start of that day.
    fn over(message: &str) -> Option<String> {
        let written = httpdate::parse_http_date(WRITTEN).unwrap();
        let end = end(message, written)?;
        let midnight = httpdate::parse_http_date("Wed, 23 Dec 2026 00:00:00 GMT").unwrap();
        let minutes = end.duration_since(midnight).unwrap().as_secs() / 60;
        Some(format!("{}:{:02}", minutes / 60, minutes % 60))
    }

    #[test]
    fn a_message_ends_two_hours_after_its_time() {
        for (message, end) in [
            (
                "We'll be carrying out a quick reboot today to adjust the PvP rota to Period B at \
                 11:30 UTC. You'll see a 45 minute countdown timer beforehand. Once the timer's \
                 done, you'll be able to log back in after a minute or two.",
                "13:30",
            ),
            (
                "All Game Worlds will be taken offline for approximately 30mins at 9.00 AM UTC \
                 Today, December 15th, for our weekly maintenance.",
                "11:00",
            ),
            ("Offline from 9:00 to 11:30 UTC.", "13:30"),
            ("Offline 9:00-11:30UTC", "13:30"),
            ("Back at 1pm (UTC)", "15:00"),
            ("Reboot at 12.15 am GMT", "2:15"),
            ("Offline at 11:00 UTC for 3 hours", "16:00"),
            ("Offline at 11:00 UTC for an hour", "14:00"),
            ("Reboot at 23:30 UTC", "25:30"),
        ] {
            assert_eq!(over(message).as_deref(), Some(end), "{message}");
        }
    }

    #[test]
    fn an_unclear_message_has_no_end() {
        for message in [
            "",
            "Logging in may fail, we're looking into it.",
            "Reboot at 11:30",
            "Reboot at 11:30 BST",
            "Reboot tomorrow at 11:30 UTC",
            "Starts today at 9:00 UTC and ends tomorrow at 9:00 UTC",
            "Reboot on Monday at 11:30 UTC",
            "Reboot on 24 December, 11:30 UTC",
            "Reboot on 24/12 at 11:30 UTC",
            "Offline at 11:00 UTC for a few hours",
            "Hours of work from 11:00 UTC",
            "The time is in UTC",
            "Reboot at 25:00 UTC",
            "Reboot at 13 pm UTC",
        ] {
            assert_eq!(over(message), None, "{message}");
        }
    }

    #[test]
    fn a_message_that_is_over_goes_unless_the_game_is_offline() {
        let file = |offline| {
            let json = format!(
                r#"{{"playDisabled":{offline},"psaEnabled":true,"psaMessage":"Reboot at 11:30 UTC"}}"#
            );
            parse(json.as_bytes(), Some(WRITTEN)).unwrap()
        };
        let at = |time: &str| {
            httpdate::parse_http_date(&format!("Wed, 23 Dec 2026 {time} GMT")).unwrap()
        };
        let text = Some("Reboot at 11:30 UTC");
        assert_eq!(file(false).text(at("13:29:59")), text);
        assert_eq!(file(false).text(at("13:30:00")), None);
        assert!(file(false).is_announcement(at("13:29:59")));
        assert!(!file(false).is_announcement(at("13:30:00")));
        assert_eq!(file(true).text(at("18:33:00")), text);
        let unknown = parse(br#"{"psaEnabled":true,"psaMessage":"At 11:30 UTC"}"#, None).unwrap();
        assert_eq!(unknown.text(at("18:33:00")), Some("At 11:30 UTC"));
    }

    fn notice(message: Option<&str>, offline: bool) -> Option<Notice> {
        Some(Notice {
            message: message.map(str::to_owned),
            until: None,
            offline,
        })
    }

    #[test]
    fn only_a_switched_on_message_counts() {
        let on = r#"{"playDisabled":true,"psaEnabled":true,"psaMessage":"📢  9.00 am UTC: Offline ~30 mins. ","banner":{}}"#;
        assert_eq!(
            parse(on.as_bytes(), None),
            notice(Some("9.00 am UTC: Offline ~30 mins."), true)
        );
        let off = r#"{"playDisabled":false,"psaEnabled":false,"psaMessage":"old"}"#;
        assert_eq!(parse(off.as_bytes(), None), notice(None, false));
        let empty = r#"{"psaEnabled":true,"psaMessage":" 📢 "}"#;
        assert_eq!(parse(empty.as_bytes(), None), notice(None, false));
    }

    #[test]
    fn rubbish_is_refused_and_long_text_is_cut() {
        for bytes in [&b""[..], b"[]", b"{}", b"<Error/>"] {
            assert_eq!(parse(bytes, None), None);
        }
        let long = format!(
            r#"{{"psaEnabled":true,"psaMessage":"{}"}}"#,
            "é".repeat(9000)
        );
        let message = parse(long.as_bytes(), None).unwrap().message.unwrap();
        assert_eq!(message.chars().count(), MAX_MESSAGE);
    }
}
