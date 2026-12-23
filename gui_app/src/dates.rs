//! Commit dates as the app shows them: "Today 15:18", "28 Oct 2026", "3 hours ago".
//!
//! In the zone and on the clock chosen under Settings → Appearance. A full date names its zone.

use core_domain::{ClockChoice, DateChoices, ZoneChoice};
use jiff::{tz::TimeZone, Timestamp, ZonedDateTime};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// What "ago" is counted in, the largest first. A month is a twelfth of a year of 365 days.
const UNITS: [(i64, &str); 6] =
    [(365 * DAY, "year"), (365 * DAY / 12, "month"), (7 * DAY, "week"), (DAY, "day"), (HOUR, "hour"), (MINUTE, "minute")];

/// Writes dates the way the settings say.
pub(crate) struct Dates {
    zone: TimeZone,
    clock: ClockChoice,
}

impl Dates {
    /// Cheap enough for every row: jiff keeps the computer's zone, and looks again now and then.
    pub(crate) fn of(choices: DateChoices) -> Self {
        let zone = match choices.zone {
            ZoneChoice::Computer => TimeZone::system(),
            ZoneChoice::Utc => TimeZone::UTC,
        };
        Self { zone, clock: choices.clock }
    }

    /// `then` as the calendar and the clock had it. A time no calendar reaches, which a broken
    /// commit can hold, is 1970.
    fn at(&self, then: i64) -> ZonedDateTime {
        Timestamp::from_second(then).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned_datetime(self.zone.clone())
    }

    fn clock(&self, at: &ZonedDateTime) -> String {
        let format = match self.clock {
            ClockChoice::Hours24 => "%H:%M",
            ClockChoice::AmPm => "%-I:%M %p",
        };
        at.strftime(format).to_string()
    }

    /// The day alone: "7 Nov 2026".
    pub(crate) fn calendar(&self, then: i64) -> String {
        self.at(then).strftime("%-d %b %Y").to_string()
    }

    /// Today and yesterday with the time, what is older by its date.
    pub(crate) fn log_date(&self, now: i64, then: i64) -> String {
        let at = self.at(then);
        let today = self.at(now).date();
        if at.date() == today {
            format!("Today {}", self.clock(&at))
        } else if today.yesterday().is_ok_and(|yesterday| at.date() == yesterday) {
            format!("Yesterday {}", self.clock(&at))
        } else {
            self.calendar(then)
        }
    }

    /// The history's date column: "07 Nov 2026 08:00", every row the same shape.
    pub(crate) fn log_datetime(&self, then: i64) -> String {
        let at = self.at(then);
        format!("{} {}", at.strftime("%d %b %Y"), self.clock(&at))
    }

    /// Date, time and zone, for the commit details.
    pub(crate) fn full_date(&self, then: i64) -> String {
        let at = self.at(then);
        format!("{} {} {}", at.strftime("%-d %b %Y"), self.clock(&at), at.strftime("%Z"))
    }

    /// As wide as [`Self::log_datetime`] gets.
    pub(crate) fn widest(&self) -> String {
        format!("00 Mmm 0000 {}", self.widest_clock())
    }

    /// As wide as [`Self::log_date`] gets.
    pub(crate) fn widest_recent(&self) -> String {
        format!("Yesterday {}", self.widest_clock())
    }

    fn widest_clock(&self) -> &'static str {
        match self.clock {
            ClockChoice::Hours24 => "00:00",
            ClockChoice::AmPm => "00:00 AM",
        }
    }

    /// "3 hours ago", in the largest unit there is one of. The date for a commit from a clock that
    /// is ahead of this one by more than a moment.
    pub(crate) fn ago(&self, now: i64, then: i64) -> String {
        let past = now.saturating_sub(then);
        if past <= -MINUTE {
            return self.log_datetime(then);
        }
        let Some((unit, name)) = UNITS.into_iter().find(|(unit, _)| past >= *unit) else {
            return "just now".to_string();
        };
        match past / unit {
            1 => format!("1 {name} ago"),
            count => format!("{count} {name}s ago"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-28 15:18:00 UTC.
    const NOW: i64 = 1_793_200_680;
    /// 2026-10-25 01:00:00 UTC, when summer time ended in Britain: 02:00 became 01:00.
    const CLOCKS_BACK: i64 = NOW - 3 * DAY - 14 * HOUR - 18 * MINUTE;

    fn dates(zone: &str, clock: ClockChoice) -> Dates {
        Dates { zone: TimeZone::get(zone).expect("a zone the app has with it"), clock }
    }

    fn utc() -> Dates {
        dates("UTC", ClockChoice::Hours24)
    }

    fn london() -> Dates {
        dates("Europe/London", ClockChoice::Hours24)
    }

    #[test]
    fn a_day_alone() {
        assert_eq!(utc().calendar(NOW), "28 Oct 2026");
        assert_eq!(utc().calendar(NOW - 21 * DAY), "7 Oct 2026");
        assert_eq!(utc().calendar(-1), "31 Dec 1969");
    }

    #[test]
    fn recent_commits_show_the_time_older_ones_the_date() {
        assert_eq!(utc().log_date(NOW, NOW - MINUTE), "Today 15:17");
        assert_eq!(utc().log_date(NOW, NOW - DAY), "Yesterday 15:18");
        assert_eq!(utc().log_date(NOW, NOW - 3 * DAY), "25 Oct 2026");
    }

    #[test]
    fn the_history_shows_every_date_with_its_time() {
        assert_eq!(utc().log_datetime(NOW), "28 Oct 2026 15:18");
        assert_eq!(utc().log_datetime(NOW - 27 * DAY), "01 Oct 2026 15:18", "the day is two digits");
    }

    #[test]
    fn a_full_date_names_its_zone() {
        assert_eq!(utc().full_date(NOW), "28 Oct 2026 15:18 UTC");
        assert_eq!(dates("Asia/Tokyo", ClockChoice::Hours24).full_date(NOW), "29 Oct 2026 00:18 JST");
    }

    #[test]
    fn a_date_has_the_time_that_was_on_the_clock_then() {
        let half = 30 * MINUTE;
        assert_eq!(london().full_date(CLOCKS_BACK - half), "25 Oct 2026 01:30 BST");
        assert_eq!(london().full_date(CLOCKS_BACK + half), "25 Oct 2026 01:30 GMT");
        assert_eq!(london().log_datetime(CLOCKS_BACK - DAY), "24 Oct 2026 02:00", "still an hour ahead");
        assert_eq!(london().log_datetime(CLOCKS_BACK + DAY), "26 Oct 2026 01:00");
    }

    #[test]
    fn yesterday_is_the_day_before_on_the_calendar_however_long_it_was() {
        // The 25th had 25 hours, so 24 hours and a half before 01:00 on the 26th is still the 25th.
        let monday = CLOCKS_BACK + DAY;
        assert_eq!(london().log_date(monday, monday - DAY - HOUR - 30 * MINUTE), "Yesterday 00:30");
        assert_eq!(london().log_date(monday, monday - DAY - 2 * HOUR - 30 * MINUTE), "24 Oct 2026");
        // Past midnight in Tokyo while it is still the 28th in London.
        let tokyo = dates("Asia/Tokyo", ClockChoice::Hours24);
        assert_eq!(tokyo.log_date(NOW, NOW - HOUR), "Yesterday 23:18");
        assert_eq!(london().log_date(NOW, NOW - HOUR), "Today 14:18");
    }

    #[test]
    fn twelve_hours_say_which_half_of_the_day() {
        let dates = dates("UTC", ClockChoice::AmPm);
        assert_eq!(dates.log_datetime(NOW), "28 Oct 2026 3:18 PM");
        assert_eq!(dates.log_date(NOW, NOW - 15 * HOUR), "Today 12:18 AM");
        assert_eq!(dates.full_date(NOW - 3 * HOUR), "28 Oct 2026 12:18 PM UTC");
    }

    #[test]
    fn how_long_ago_in_the_largest_whole_unit() {
        let ago = |past: i64| utc().ago(NOW, NOW - past);
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(MINUTE), "1 minute ago");
        assert_eq!(ago(59 * MINUTE), "59 minutes ago");
        assert_eq!(ago(HOUR), "1 hour ago");
        assert_eq!(ago(3 * HOUR + 50 * MINUTE), "3 hours ago");
        assert_eq!(ago(DAY), "1 day ago");
        assert_eq!(ago(6 * DAY), "6 days ago");
        assert_eq!(ago(7 * DAY), "1 week ago");
        assert_eq!(ago(29 * DAY), "4 weeks ago");
        assert_eq!(ago(31 * DAY), "1 month ago");
        assert_eq!(ago(364 * DAY), "11 months ago");
        assert_eq!(ago(365 * DAY), "1 year ago");
        assert_eq!(ago(800 * DAY), "2 years ago");
    }

    #[test]
    fn a_commit_from_a_clock_that_is_ahead_shows_its_date() {
        assert_eq!(utc().ago(NOW, NOW + 30), "just now", "clocks differ by seconds");
        assert_eq!(utc().ago(NOW, NOW + 2 * HOUR), "28 Oct 2026 17:18");
    }

    #[test]
    fn the_settings_choose_the_zone() {
        let utc = Dates::of(DateChoices { zone: ZoneChoice::Utc, ..DateChoices::default() });
        assert_eq!(utc.full_date(NOW), "28 Oct 2026 15:18 UTC");
        assert_eq!(Dates::of(DateChoices::default()).zone, TimeZone::system());
        assert_eq!(Dates::of(DateChoices { clock: ClockChoice::AmPm, ..DateChoices::default() }).clock, ClockChoice::AmPm);
    }
}
