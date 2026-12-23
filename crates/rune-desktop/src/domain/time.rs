//! How long ago something happened, as a value. The words for it live in
//! `strings::time`, so there is one formatter for the whole app.
//!
//! The daemon sends times two ways: whole seconds since 1970 as a string of
//! digits, and RFC 3339 text. Both parse here.

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WEEK: i64 = 7 * DAY;
/// A string of digits at or above this is milliseconds, below it seconds.
/// As seconds it is the year 5138; as milliseconds, March 1973.
const MILLISECONDS_FROM: i64 = 100_000_000_000;

/// A calendar day in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    pub year: i64,
    pub month: u8,
    pub day: u8,
}

/// How long ago a moment was, at the precision people read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    /// Under a minute ago, or in the future: clocks on two machines differ
    /// by a little, and "in 3 seconds" would read as a bug.
    JustNow,
    Minutes(i64),
    Hours(i64),
    Days(i64),
    /// A week or more ago: the day it happened.
    On(Date),
}

impl Age {
    /// The age at `now` of a moment `then`, both in seconds since 1970.
    #[must_use]
    pub const fn between(then: i64, now: i64) -> Self {
        let elapsed = now.saturating_sub(then);
        if elapsed < MINUTE {
            Self::JustNow
        } else if elapsed < HOUR {
            Self::Minutes(elapsed / MINUTE)
        } else if elapsed < DAY {
            Self::Hours(elapsed / HOUR)
        } else if elapsed < WEEK {
            Self::Days(elapsed / DAY)
        } else {
            Self::On(Date::from_seconds(then))
        }
    }
}

impl Date {
    /// The UTC day containing a moment given in seconds since 1970.
    #[must_use]
    pub const fn from_seconds(seconds: i64) -> Self {
        // Howard Hinnant's `civil_from_days`.
        let days = seconds.div_euclid(DAY) + 719_468;
        let era = days.div_euclid(146_097);
        let day_of_era = days.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 {
            shifted_month + 3
        } else {
            shifted_month - 9
        };
        let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
        // `month` is 1..=12 and `day` 1..=31 by construction.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Self {
            year,
            month: month as u8,
            day: day as u8,
        }
    }

    /// Days from 1970-01-01 to this day.
    const fn days(self) -> i64 {
        // Howard Hinnant's `days_from_civil`.
        let year = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        };
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month = self.month as i64;
        let shifted_month = if month > 2 { month - 3 } else { month + 9 };
        let day_of_year = (153 * shifted_month + 2) / 5 + self.day as i64 - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }
}

/// Parse a time the daemon sent into seconds since 1970. `None` when the
/// text is neither digits nor RFC 3339.
#[must_use]
pub fn parse_timestamp(value: &str) -> Option<i64> {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        let number: i64 = value.parse().ok()?;
        return Some(if number < MILLISECONDS_FROM {
            number
        } else {
            number / 1000
        });
    }
    parse_rfc3339(value)
}

/// `2026-03-04T05:06:07Z`, with optional fractional seconds and a `Z` or
/// `+hh:mm` offset. A space may stand for the `T`; no offset means UTC.
fn parse_rfc3339(value: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = value.get(range)?;
        digits
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let separator = |at: usize, allowed: &[u8]| -> Option<()> {
        allowed.contains(value.as_bytes().get(at)?).then_some(())
    };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    separator(4, b"-")?;
    separator(7, b"-")?;
    separator(10, b"Tt ")?;
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    separator(13, b":")?;
    separator(16, b":")?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let rest = value.get(19..)?;
    let rest = match rest.strip_prefix('.') {
        Some(fraction) => fraction.trim_start_matches(|c: char| c.is_ascii_digit()),
        None => rest,
    };
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hours: i64 = rest.get(1..3)?.parse().ok()?;
            let minutes: i64 = rest.get(rest.len().checked_sub(2)?..)?.parse().ok()?;
            sign * (hours * HOUR + minutes * MINUTE)
        }
    };
    let date = Date {
        year,
        month: u8::try_from(month).ok()?,
        day: u8::try_from(day).ok()?,
    };
    Some(date.days() * DAY + hour * HOUR + minute * MINUTE + second - offset)
}

#[cfg(test)]
mod tests {
    use super::{Age, DAY, Date, HOUR, MINUTE, parse_timestamp};

    const NOW: i64 = 1_766_400_000;

    #[test]
    fn ages_step_from_minutes_to_hours_to_days_to_a_date() {
        assert_eq!(Age::between(NOW - 59, NOW), Age::JustNow);
        assert_eq!(Age::between(NOW - MINUTE, NOW), Age::Minutes(1));
        assert_eq!(Age::between(NOW - 59 * MINUTE - 59, NOW), Age::Minutes(59));
        assert_eq!(Age::between(NOW - HOUR, NOW), Age::Hours(1));
        assert_eq!(Age::between(NOW - 23 * HOUR, NOW), Age::Hours(23));
        assert_eq!(Age::between(NOW - DAY, NOW), Age::Days(1));
        assert_eq!(Age::between(NOW - 6 * DAY - 23 * HOUR, NOW), Age::Days(6));
        assert_eq!(
            Age::between(NOW - 7 * DAY, NOW),
            Age::On(Date::from_seconds(NOW - 7 * DAY))
        );
    }

    #[test]
    fn a_moment_in_the_future_is_just_now() {
        assert_eq!(Age::between(NOW + 500, NOW), Age::JustNow);
    }

    #[test]
    fn dates_are_utc_calendar_days() {
        let date = |year, month, day| Date { year, month, day };
        assert_eq!(Date::from_seconds(0), date(1970, 1, 1));
        assert_eq!(Date::from_seconds(-1), date(1969, 12, 31));
        assert_eq!(Date::from_seconds(951_782_400), date(2000, 2, 29));
        assert_eq!(Date::from_seconds(1_766_361_600), date(2025, 12, 22));
        assert_eq!(Date::from_seconds(1_766_361_599), date(2025, 12, 21));
    }

    #[test]
    fn digits_are_seconds_unless_too_big_to_be() {
        assert_eq!(parse_timestamp("1766400000"), Some(1_766_400_000));
        assert_eq!(parse_timestamp(" 1766400000 "), Some(1_766_400_000));
        assert_eq!(parse_timestamp("1766400000123"), Some(1_766_400_000));
    }

    #[test]
    fn rfc_3339_text_parses_with_fractions_and_offsets() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2025-12-22T00:00:00Z"), Some(1_766_361_600));
        assert_eq!(
            parse_timestamp("2025-12-22T00:00:00.123456Z"),
            Some(1_766_361_600)
        );
        assert_eq!(
            parse_timestamp("2025-12-22T02:00:00+02:00"),
            Some(1_766_361_600)
        );
        assert_eq!(
            parse_timestamp("2025-12-21T19:30:00-04:30"),
            Some(1_766_361_600)
        );
        assert_eq!(parse_timestamp("2025-12-22 00:00:00"), Some(1_766_361_600));
    }

    #[test]
    fn anything_else_is_not_a_time() {
        for text in [
            "",
            "yesterday",
            "2025-13-01T00:00:00Z",
            "2025-12-22",
            "12:00",
            "-5",
        ] {
            assert_eq!(parse_timestamp(text), None, "{text:?}");
        }
    }
}
