//! How worn the Play button is, and when it is new again.
//!
//! Days are counted from 1 January 1970, in the time zone of the computer.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    New,
    #[default]
    LightlyUsed,
    Worn,
    Old,
    /// As worn as its clicks make it.
    WearsWithUse,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Slowly,
    #[default]
    Normally,
    Quickly,
}

impl Speed {
    /// After so many clicks it is old.
    pub fn clicks(self) -> u32 {
        match self {
            Speed::Slowly => 300,
            Speed::Normally => 100,
            Speed::Quickly => 30,
        }
    }
}

/// When it is new again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Renewal {
    /// On Monday.
    #[default]
    EveryWeek,
    /// On the first day.
    EveryMonth,
    Never,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayButton {
    pub look: Look,
    pub speed: Speed,
    pub renewal: Renewal,
    /// Since it was new.
    pub clicks: u32,
    /// The day from which the time until it is new counts.
    pub since: i64,
}

impl PlayButton {
    /// From 0 for new to 1 for old.
    pub fn wear(&self) -> f32 {
        match self.look {
            Look::New => 0.0,
            Look::LightlyUsed => 1.0 / 3.0,
            Look::Worn => 2.0 / 3.0,
            Look::Old => 1.0,
            Look::WearsWithUse => (self.clicks as f32 / self.speed.clicks() as f32).min(1.0),
        }
    }

    /// A game was started with it.
    pub fn click(&mut self, today: i64) {
        if self.look != Look::WearsWithUse {
            return;
        }
        // The clock was far ahead. Without this it would stay worn until then.
        // A day is nothing: in another time zone it may still be yesterday.
        let was_ahead = self.since > today + 1;
        if self.clicks == 0 || was_ahead {
            self.since = today;
        }
        self.clicks = self.clicks.saturating_add(1);
    }

    /// Counts from today. Otherwise a look at the other choices could make it
    /// new at once.
    pub fn choose_renewal(&mut self, renewal: Renewal, today: i64) {
        self.renewal = renewal;
        self.since = today;
    }

    /// Makes it new when its time has come. Returns whether anything changed.
    pub fn renew(&mut self, today: i64) -> bool {
        if self.clicks == 0 {
            return false;
        }
        let period = match self.renewal {
            Renewal::EveryWeek => week,
            Renewal::EveryMonth => month,
            Renewal::Never => return false,
        };
        let is_over = period(today) > period(self.since);
        if is_over {
            self.clicks = 0;
        }
        is_over
    }
}

/// Counts weeks that start on Monday. 1 January 1970 was a Thursday.
fn week(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}

/// Counts months. Years start in March here: then the leap day is the last
/// one, and every month starts at the same day of the year.
fn month(day: i64) -> i64 {
    const FOUR_CENTURIES: i64 = 146_097;
    // From 1 March of the year 0.
    let day = day + 719_468;
    let (centuries, day) = (
        day.div_euclid(FOUR_CENTURIES),
        day.rem_euclid(FOUR_CENTURIES),
    );
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    (centuries * 400 + year) * 12 + month
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday 1 January 2027.
    const NEW_YEAR: i64 = 20_819;

    fn used(renewal: Renewal, since: i64) -> PlayButton {
        PlayButton {
            look: Look::WearsWithUse,
            renewal,
            clicks: 7,
            since,
            ..Default::default()
        }
    }

    #[test]
    fn a_fixed_look_never_changes() {
        for (look, wear) in [
            (Look::New, 0.0),
            (Look::LightlyUsed, 1.0 / 3.0),
            (Look::Worn, 2.0 / 3.0),
            (Look::Old, 1.0),
        ] {
            let mut button = PlayButton {
                look,
                ..Default::default()
            };
            button.click(NEW_YEAR);
            assert_eq!(button.wear(), wear, "{look:?}");
            assert_eq!(button.clicks, 0, "{look:?}");
        }
    }

    #[test]
    fn every_click_wears_it_until_it_is_old() {
        for (speed, clicks) in [
            (Speed::Slowly, 300),
            (Speed::Normally, 100),
            (Speed::Quickly, 30),
        ] {
            let mut button = PlayButton {
                look: Look::WearsWithUse,
                speed,
                ..Default::default()
            };
            assert_eq!(button.wear(), 0.0);
            let mut before = 0.0;
            for _ in 0..clicks {
                button.click(NEW_YEAR);
                assert!(button.wear() > before);
                before = button.wear();
            }
            assert_eq!(before, 1.0);
            button.click(NEW_YEAR);
            assert_eq!(button.wear(), 1.0);
        }
        let mut button = used(Renewal::Never, NEW_YEAR);
        button.clicks = u32::MAX;
        button.click(NEW_YEAR);
        assert_eq!(button.wear(), 1.0);
    }

    #[test]
    fn it_is_new_on_monday_or_on_the_first() {
        use Renewal::*;
        for (renewal, since, today, is_new) in [
            // To Sunday, to Monday, and after weeks without Lodestone.
            (EveryWeek, NEW_YEAR, NEW_YEAR + 2, false),
            (EveryWeek, NEW_YEAR, NEW_YEAR + 3, true),
            (EveryWeek, NEW_YEAR + 3, NEW_YEAR + 9, false),
            (EveryWeek, NEW_YEAR, NEW_YEAR + 40, true),
            // A week goes on in the next year.
            (EveryWeek, NEW_YEAR - 1, NEW_YEAR, false),
            (EveryMonth, NEW_YEAR - 1, NEW_YEAR, true),
            (EveryMonth, NEW_YEAR, NEW_YEAR + 30, false),
            (EveryMonth, NEW_YEAR, NEW_YEAR + 31, true),
            // From 28 February 2027 to 1 March, and around 29 February 2028.
            (EveryMonth, NEW_YEAR + 31, NEW_YEAR + 58, false),
            (EveryMonth, NEW_YEAR + 58, NEW_YEAR + 59, true),
            (EveryMonth, NEW_YEAR + 423, NEW_YEAR + 424, false),
            (EveryMonth, NEW_YEAR + 424, NEW_YEAR + 425, true),
            // The same month of another year.
            (EveryMonth, NEW_YEAR, NEW_YEAR + 365, true),
            (Never, NEW_YEAR, NEW_YEAR + 4_000, false),
        ] {
            let mut button = used(renewal, since);
            assert_eq!(button.renew(today), is_new, "{renewal:?} {since} {today}");
            assert_eq!(button.clicks == 0, is_new);
            // Only once.
            assert!(!button.renew(today));
        }
    }

    #[test]
    fn a_clock_that_was_behind_for_a_while_changes_nothing() {
        let mut button = used(Renewal::EveryWeek, NEW_YEAR);
        let before = button.clone();
        assert!(!button.renew(NEW_YEAR - 4_000));
        assert!(!button.renew(NEW_YEAR));
        assert_eq!(button, before);
        // West on a Monday it is Sunday again.
        let mut button = used(Renewal::EveryWeek, NEW_YEAR + 3);
        button.click(NEW_YEAR + 2);
        assert!(!button.renew(NEW_YEAR + 3));
        assert_eq!(button.clicks, 8);
    }

    #[test]
    fn a_clock_that_was_far_ahead_does_not_stop_renewing() {
        let mut button = used(Renewal::EveryWeek, NEW_YEAR + 5_000);
        assert!(!button.renew(NEW_YEAR));
        button.click(NEW_YEAR);
        assert_eq!(button.clicks, 8);
        assert!(button.renew(NEW_YEAR + 3));
    }

    #[test]
    fn another_renewal_counts_from_the_day_it_was_chosen() {
        let mut button = used(Renewal::Never, NEW_YEAR - 90);
        button.choose_renewal(Renewal::EveryWeek, NEW_YEAR);
        assert!(!button.renew(NEW_YEAR));
        assert!(button.renew(NEW_YEAR + 3));
    }

    #[test]
    fn time_before_the_first_click_does_not_count() {
        let mut button = used(Renewal::EveryWeek, 0);
        button.clicks = 0;
        assert!(!button.renew(NEW_YEAR));
        button.click(NEW_YEAR);
        assert!(!button.renew(NEW_YEAR));
        assert_eq!(button.clicks, 1);
    }
}
