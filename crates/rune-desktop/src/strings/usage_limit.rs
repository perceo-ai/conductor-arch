//! The card above the composer of a chat that a usage limit stopped.

use archductor_core::turn_stop::ChatStop;

use crate::domain::Date;

pub const LABEL: &str = "Usage limit";
pub const CONTINUE_LATER: &str = "Continue after the reset";
pub const CONTINUE_NOW: &str = "Continue now";
pub const TAKE_BACK: &str = "Don't continue";
pub const FAILED: &str = "That could not be changed";
pub const QUEUE_HEADING: &str = "Waiting for the usage limit";
pub const UNKNOWN_RESET: &str = "When it resets is not known.";

const DAY: i64 = 86_400;
/// The pause after a reset, and a little more.
const SOON: i64 = 120;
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

/// `5-hour usage limit reached`.
#[must_use]
pub fn title(stop: &ChatStop) -> String {
    format!("{} reached", stop.limit_name())
}

/// When the limit resets, in the reader's own time. `utc_offset` is how far
/// that is ahead of UTC, in seconds.
#[must_use]
pub fn resets(at: i64, utc_offset: i64, now: i64) -> String {
    let verb = if at <= now { "It reset" } else { "Resets" };
    format!("{verb} {}.", moment(at, utc_offset, now))
}

/// `today at 3:40 PM`.
fn moment(at: i64, utc_offset: i64, now: i64) -> String {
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

/// When what waits goes out. A limit that another chat ran into can last
/// longer than the one on the card, so a later time is told in full.
fn when(at: i64, stop: &ChatStop, utc_offset: i64, now: i64) -> String {
    let reset = stop.resets_at.unwrap_or(at);
    if at > reset.max(now) + SOON {
        let moment = moment(at, utc_offset, now);
        format!("{moment}, because another limit of this account is used up")
    } else if reset <= now {
        "shortly".to_owned()
    } else {
        "about a minute after the reset".to_owned()
    }
}

/// What happens next. `queued` counts the messages the reader has waiting,
/// without the one that continues the chat.
#[must_use]
pub fn next(stop: &ChatStop, queued: usize, utc_offset: i64, now: i64) -> String {
    let (are, they) = match queued {
        1 => ("1 queued message is waiting".to_owned(), "It is sent"),
        _ => (
            format!("{queued} queued messages are waiting"),
            "They are sent",
        ),
    };
    let Some(at) = stop.sends_at else {
        return match queued {
            0 => "The agent did not finish its last turn.".to_owned(),
            _ => format!("{are}. {they} when you continue or send another."),
        };
    };
    let when = when(at, stop, utc_offset, now);
    match (stop.continuing, queued) {
        (true, 0) => format!("The agent continues {when}."),
        (true, 1) => format!("The agent continues {when}. Then your queued message is sent."),
        (true, _) => {
            format!("The agent continues {when}. Then your {queued} queued messages are sent.")
        }
        (false, 0) => "The agent did not finish its last turn.".to_owned(),
        (false, _) => format!("{are}. {they} {when}."),
    }
}

#[cfg(test)]
mod tests {
    use super::resets;

    /// 2025-12-22 10:40 UTC.
    const NOW: i64 = 1_766_400_000;
    const HOUR: i64 = 3_600;

    #[test]
    fn a_reset_is_told_in_the_readers_own_time() {
        assert_eq!(resets(NOW + HOUR, 0, NOW), "Resets today at 11:40 AM.");
        assert_eq!(
            resets(NOW + HOUR, -8 * HOUR, NOW),
            "Resets today at 3:40 AM."
        );
        // Past midnight there, though not in UTC.
        assert_eq!(
            resets(NOW + 5 * HOUR, 9 * HOUR, NOW),
            "Resets tomorrow at 12:40 AM."
        );
        assert_eq!(
            resets(NOW + 72 * HOUR, 0, NOW),
            "Resets on December 25 at 10:40 AM."
        );
        assert_eq!(resets(NOW - HOUR, 0, NOW), "It reset today at 9:40 AM.");
        assert_eq!(
            resets(NOW - 11 * HOUR, 0, NOW),
            "It reset yesterday at 11:40 PM."
        );
    }
}
