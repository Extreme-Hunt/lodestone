//! Jagex's maintenance notices, one small file per game.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use super::servers::Servers;

pub const MAX_BYTES: u64 = 64 * 1024;
const MAX_MESSAGE: usize = 400;
const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
/// Work can run late. After this the light no longer warns, when Lodestone
/// didn't see the servers go down and come back.
const PROBABLY_OVER: Duration = Duration::from_secs(HOUR / 2);
/// And after this the notice goes too.
const SURELY_OVER: Duration = Duration::from_secs(2 * HOUR);
/// It can also start before its time.
const EARLY: Duration = Duration::from_secs(HOUR / 4);

/// What Jagex says about one game right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notice {
    pub message: Option<String>,
    /// To know when the message is about something that is over. Jagex can
    /// leave it on for the rest of the day.
    pub work: Option<Work>,
    /// Jagex's own launcher doesn't let you play now.
    pub offline: bool,
}

/// The work that a message announces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Work {
    pub at: SystemTime,
    /// As planned.
    pub done: SystemTime,
}

impl Notice {
    /// What to show at `now`, if anything.
    pub fn text(&self, now: SystemTime) -> Option<&str> {
        if self.offline {
            let unexplained = "Jagex has taken this game offline for now.";
            return Some(self.message.as_deref().unwrap_or(unexplained));
        }
        let is_over = self.work.is_some_and(|work| work.done + SURELY_OVER <= now);
        self.message.as_deref().filter(|_| !is_over)
    }

    /// To remember that the user closed what [`Self::text`] says. Jagex uses the
    /// same words every week, so the time of the work is in it.
    pub fn mark(&self, now: SystemTime) -> Option<String> {
        let text = self.text(now)?;
        let at = self.work.and_then(|w| w.at.duration_since(UNIX_EPOCH).ok());
        Some(match at {
            Some(at) => format!("{text}\n{}", at.as_secs()),
            None => text.to_owned(),
        })
    }

    /// Whether announced work is still to come or going on.
    pub fn is_announcement(&self, now: SystemTime) -> bool {
        self.message.is_some()
            && self
                .work
                .is_some_and(|work| now < work.done + PROBABLY_OVER)
    }

    /// Whether the servers can go down any moment.
    pub fn is_near(&self, now: SystemTime) -> bool {
        self.is_announcement(now) && self.work.is_some_and(|work| work.at <= now + EARLY)
    }
}

/// Follows the servers of one game through the work in a notice.
#[derive(Debug, Default)]
pub struct Restart {
    message: Option<String>,
    /// The same words can announce other work a week later.
    work: Option<Work>,
    were_down: bool,
    are_back: bool,
}

impl Restart {
    pub fn saw(&mut self, notice: &Notice, servers: Servers, now: SystemTime) {
        if !self.is_about(notice) {
            *self = Self {
                message: notice.message.clone(),
                work: notice.work,
                ..Self::default()
            };
        }
        let Some(work) = notice.work else { return };
        match servers {
            // Something else may be wrong hours before.
            Servers::Offline => self.were_down |= work.at <= now + EARLY,
            Servers::Online(_) => self.are_back |= self.were_down && work.at <= now,
            Servers::Unknown => {}
        }
    }

    /// Whether the servers went down and came back, so the notice is history.
    pub fn is_over(&self, notice: &Notice) -> bool {
        self.are_back && self.is_about(notice) && !notice.offline
    }

    fn is_about(&self, notice: &Notice) -> bool {
        self.message == notice.message && self.work == notice.work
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
        work: written.and_then(|written| work(&message, written)),
        message: (file.psa_enabled && !message.is_empty()).then_some(message),
        offline: file.play_disabled,
    })
}

/// When the work in a message like "a quick reboot today at 11:30 UTC" is, if
/// that was written at `written`. `None` when the text isn't clear: then it stays for as
/// long as Jagex leaves it on.
fn work(message: &str, written: SystemTime) -> Option<Work> {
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
    let mut at = written - written % DAY + time?;
    // Written in the evening about the next morning.
    if at + lasts + SURELY_OVER.as_secs() <= written && !has("today") {
        at += DAY;
    }
    let at = UNIX_EPOCH + Duration::from_secs(at);
    let done = at + Duration::from_secs(lasts);
    Some(Work { at, done })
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
        let end = work(message, written)?.done + SURELY_OVER;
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
            ("Reboot at 12.15 am GMT", "26:15"),
            ("Reboot today at 7:00 UTC", "9:00"),
            ("Reboot at 9:00 UTC", "11:00"),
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
        assert!(file(false).is_announcement(at("10:00:00")));
        assert!(file(false).is_announcement(at("11:59:59")));
        assert!(!file(false).is_announcement(at("12:00:00")));
        let near = ["11:14:59", "11:15:00", "11:59:59", "12:00:00"];
        let near = near.map(|time| file(false).is_near(at(time)));
        assert_eq!(near, [false, true, true, false]);
        assert_eq!(file(true).text(at("18:33:00")), text);
        let unknown = parse(br#"{"psaEnabled":true,"psaMessage":"At 11:30 UTC"}"#, None).unwrap();
        assert_eq!(unknown.text(at("18:33:00")), Some("At 11:30 UTC"));
    }

    fn notice(message: Option<&str>, offline: bool) -> Option<Notice> {
        Some(Notice {
            message: message.map(str::to_owned),
            work: None,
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
    fn a_restart_is_over_once_the_servers_are_back() {
        const ON: Servers = Servers::Online(None);
        const OFF: Servers = Servers::Offline;
        let json = br#"{"psaEnabled":true,"psaMessage":"Reboot at 11:30 UTC"}"#;
        let notice = parse(json, Some(WRITTEN)).unwrap();
        let is_over = |seen: &[(&str, Servers)]| {
            let mut restart = Restart::default();
            for (time, servers) in seen {
                let time = format!("Wed, 23 Dec 2026 {time}:00 GMT");
                restart.saw(&notice, *servers, httpdate::parse_http_date(&time).unwrap());
            }
            restart
        };
        for (seen, over) in [
            (&[("11:31", OFF), ("11:33", ON)][..], true),
            // A little early.
            (&[("11:20", OFF), ("11:30", ON)], true),
            // Then it can go down again.
            (&[("11:20", OFF), ("11:25", ON)], false),
            // Something else.
            (&[("10:30", OFF), ("11:35", ON)], false),
            (&[("11:20", ON), ("11:35", ON)], false),
            (&[("11:31", OFF)], false),
            (&[("11:31", OFF), ("11:33", Servers::Unknown)], false),
            (&[("11:31", Servers::Unknown), ("11:33", ON)], false),
        ] {
            assert_eq!(is_over(seen).is_over(&notice), over, "{seen:?}");
        }

        let mut restart = is_over(&[("11:31", OFF), ("11:33", ON)]);
        let still_off = Notice {
            offline: true,
            ..notice.clone()
        };
        assert!(!restart.is_over(&still_off));
        // The same words a week later.
        let next = parse(json, Some("Wed, 30 Dec 2026 10:00:58 GMT")).unwrap();
        assert_eq!(next.message, notice.message);
        assert!(!restart.is_over(&next));
        let mut another = notice.clone();
        another.message = Some("Another at 11:30 UTC".into());
        assert!(!restart.is_over(&another));
        restart.saw(&another, ON, notice.work.unwrap().at);
        assert!(!restart.is_over(&another));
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
