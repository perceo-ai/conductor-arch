//! How long ago something happened. The one formatter for the whole app.

use crate::domain::{Age, Date, parse_timestamp};

pub const JUST_NOW: &str = "Just now";

const DAY: i64 = 86_400;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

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

/// `today at 3:40 PM`, for the reader. `at` and `now` are in seconds since
/// 1970; `utc_offset` is how far the reader's time is ahead of UTC at `at`.
#[must_use]
pub fn moment(at: i64, utc_offset: i64, now: i64) -> String {
    let (at, now) = (at + utc_offset, now + utc_offset);
    let time = time_of_day(at);
    match at.div_euclid(DAY) - now.div_euclid(DAY) {
        0 => format!("today at {time}"),
        1 => format!("tomorrow at {time}"),
        -1 => format!("yesterday at {time}"),
        _ => {
            let date = Date::from_seconds(at);
            let month = usize::from(date.month).checked_sub(1);
            let month = month.and_then(|month| MONTHS.get(month)).unwrap_or(&"");
            format!("on {month} {} at {time}", date.day)
        }
    }
}

/// `3:40 PM`, for a time on the clock.
#[must_use]
pub fn clock(hour: u8, minute: u8) -> String {
    time_of_day((i64::from(hour) * 60 + i64::from(minute)) * 60)
}

/// `3:40 PM`.
fn time_of_day(local: i64) -> String {
    let minutes = local.rem_euclid(DAY) / 60;
    let (hour, minute) = (minutes / 60, minutes % 60);
    let half = if hour < 12 { "AM" } else { "PM" };
    let hour = match hour % 12 {
        0 => 12,
        hour => hour,
    };
    format!("{hour}:{minute:02} {half}")
}

/// `today at 3:40 PM to 3:41 PM`. Each end comes with how far the reader's
/// time was ahead of UTC then.
#[must_use]
pub fn period(from: (i64, i64), to: (i64, i64), now: i64) -> String {
    let (start, end) = (from.0 + from.1, to.0 + to.1);
    let until = if start.div_euclid(DAY) == end.div_euclid(DAY) {
        time_of_day(end)
    } else {
        moment(to.0, to.1, now)
    };
    format!("{} to {until}", moment(from.0, from.1, now))
}

#[cfg(test)]
mod tests {
    use super::{elapsed, period, relative};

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
    fn a_period_names_the_day_once() {
        // NOW is 10:40 in the morning, UTC.
        let at = |minutes: i64, offset: i64| (NOW - minutes * 60, offset);
        assert_eq!(
            period(at(70, 0), at(5, 0), NOW),
            "today at 9:30 AM to 10:35 AM"
        );
        assert_eq!(
            period(at(70, 7_200), at(5, 7_200), NOW),
            "today at 11:30 AM to 12:35 PM"
        );
        let over_midnight = period(at(700, 0), at(600, 0), NOW);
        assert_eq!(over_midnight, "yesterday at 11:00 PM to today at 12:40 AM");
    }

    #[test]
    fn text_that_is_not_a_time_is_shown_as_it_came() {
        assert_eq!(relative("soon", NOW), "soon");
    }
}
