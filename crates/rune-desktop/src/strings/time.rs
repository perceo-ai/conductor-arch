//! How long ago something happened. The one formatter for the whole app.

use crate::domain::{Age, Date, parse_timestamp};

pub const JUST_NOW: &str = "Just now";

/// `Just now`, `5m ago`, `3h ago`, `2d ago`, then the date.
#[must_use]
pub fn age(age: Age) -> String {
    match age {
        Age::JustNow => JUST_NOW.to_owned(),
        Age::Minutes(n) => format!("{n}m ago"),
        Age::Hours(n) => format!("{n}h ago"),
        Age::Days(n) => format!("{n}d ago"),
        Age::On(day) => date(day),
    }
}

/// `2026-03-04`: sorts as text and reads the same everywhere.
#[must_use]
pub fn date(day: Date) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}

/// A time the daemon sent, as people read it at `now` (seconds since
/// 1970). Text that is not a time is shown as it came.
#[must_use]
pub fn relative(value: &str, now: i64) -> String {
    parse_timestamp(value).map_or_else(|| value.to_owned(), |then| age(Age::between(then, now)))
}

/// How long something has been going: `8s`, `4m 05s`, `2h 10m`.
#[must_use]
pub fn elapsed(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3_600, seconds / 60 % 60);
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, _) => format!("{minutes}m {:02}s", seconds % 60),
        _ => format!("{hours}h {minutes:02}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::{elapsed, relative};

    #[test]
    fn elapsed_time_drops_what_no_longer_matters() {
        let shown = [0, 59, 60, 245, 3_600, 7_859].map(elapsed);
        assert_eq!(shown, ["0s", "59s", "1m 00s", "4m 05s", "1h 00m", "2h 10m"]);
    }

    const NOW: i64 = 1_766_400_000;

    #[test]
    fn reads_seconds_and_rfc_3339_the_same_way() {
        assert_eq!(relative("1766399990", NOW), "Just now");
        assert_eq!(relative("1766399700", NOW), "5m ago");
        assert_eq!(relative("1766389200", NOW), "3h ago");
        assert_eq!(relative("2025-12-20T10:40:00Z", NOW), "2d ago");
        assert_eq!(relative("2025-12-01T00:00:00Z", NOW), "2025-12-01");
        assert_eq!(relative("1766400600", NOW), "Just now");
    }

    #[test]
    fn text_that_is_not_a_time_is_shown_as_it_came() {
        assert_eq!(relative("soon", NOW), "soon");
    }
}
