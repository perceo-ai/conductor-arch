//! When a schedule runs, in this machine's own time.
//!
//! The day a clock is put forward has a time that does not exist: the run
//! comes at the first minute after it. The day it is put back has one twice:
//! the run comes the first time only.

use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    /// Of a day counted from 1970-01-01, a Thursday.
    fn of_day(day: i64) -> Self {
        Self::ALL[usize::try_from((day + 3).rem_euclid(7)).unwrap_or(0)]
    }

    #[must_use]
    pub const fn short(self) -> &'static str {
        match self {
            Self::Monday => "Mon",
            Self::Tuesday => "Tue",
            Self::Wednesday => "Wed",
            Self::Thursday => "Thu",
            Self::Friday => "Fri",
            Self::Saturday => "Sat",
            Self::Sunday => "Sun",
        }
    }

    /// From a name or its first three letters.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|day| {
            let full = format!("{day:?}").to_ascii_lowercase();
            word == full || word == full[..3]
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "every", rename_all = "snake_case")]
pub enum When {
    Hour {
        minute: u8,
    },
    Day {
        hour: u8,
        minute: u8,
    },
    /// Monday to Friday.
    Weekday {
        hour: u8,
        minute: u8,
    },
    Week {
        days: Vec<Weekday>,
        hour: u8,
        minute: u8,
    },
}

impl When {
    pub(super) fn checked(mut self) -> Result<Self> {
        let (hour, minute) = match &self {
            Self::Hour { minute } => (0, *minute),
            Self::Day { hour, minute }
            | Self::Weekday { hour, minute }
            | Self::Week { hour, minute, .. } => (*hour, *minute),
        };
        anyhow::ensure!(
            hour < 24 && minute < 60,
            "There is no such time: {hour:02}:{minute:02}"
        );
        if let Self::Week { days, .. } = &mut self {
            anyhow::ensure!(!days.is_empty(), "Choose at least one day of the week");
            days.sort_unstable();
            days.dedup();
        }
        Ok(self)
    }

    /// In words, such as `Mon, Thu at 09:00`.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Hour { minute: 0 } => "Every hour, on the hour".to_owned(),
            Self::Hour { minute: 1 } => "Every hour, 1 minute past".to_owned(),
            Self::Hour { minute } => format!("Every hour, {minute} minutes past"),
            Self::Day { hour, minute } => format!("Every day at {hour:02}:{minute:02}"),
            Self::Weekday { hour, minute } => {
                format!("Monday to Friday at {hour:02}:{minute:02}")
            }
            Self::Week { days, hour, minute } => {
                let days: Vec<_> = days.iter().map(|day| day.short()).collect();
                format!("{} at {hour:02}:{minute:02}", days.join(", "))
            }
        }
    }

    fn is_on(&self, day: Weekday) -> bool {
        match self {
            Self::Hour { .. } | Self::Day { .. } => true,
            Self::Weekday { .. } => day <= Weekday::Friday,
            Self::Week { days, .. } => days.contains(&day),
        }
    }

    /// The first time after `after` (epoch seconds). `None` only when the
    /// machine cannot say what time it is here.
    #[must_use]
    pub fn next_after(&self, after: i64, zone: &impl Zone) -> Option<i64> {
        let (hour, minute) = match self {
            Self::Hour { minute } => {
                // Real hours, so that none is left out or counted twice.
                let first = after.div_euclid(MINUTE) * MINUTE + MINUTE;
                return (0..121).map(|step| first + step * MINUTE).find(|&at| {
                    zone.offset(at).is_some_and(|offset| {
                        (at + offset).rem_euclid(HOUR) == i64::from(*minute) * MINUTE
                    })
                });
            }
            Self::Day { hour, minute }
            | Self::Weekday { hour, minute }
            | Self::Week { hour, minute, .. } => (i64::from(*hour), i64::from(*minute)),
        };
        let today = (after + zone.offset(after)?).div_euclid(DAY);
        // A week and a day, since today's time may be over.
        (today..=today + 8)
            .filter(|&day| self.is_on(Weekday::of_day(day)))
            .filter_map(|day| on_the_clock(day * DAY + hour * HOUR + minute * MINUTE, zone))
            .find(|&at| at > after)
    }
}

/// How far a machine's own time is ahead of UTC.
pub trait Zone {
    /// In seconds, at `at` (epoch seconds).
    fn offset(&self, at: i64) -> Option<i64>;
}

/// This machine's. SQLite knows its rules, so no other library is needed.
pub struct Here(Connection);

impl Here {
    pub fn new() -> Result<Self> {
        Ok(Self(Connection::open_in_memory()?))
    }
}

impl Zone for Here {
    fn offset(&self, at: i64) -> Option<i64> {
        self.0
            .prepare_cached(
                "SELECT CAST(strftime('%s', ?1, 'unixepoch', 'localtime') AS INTEGER) - ?1",
            )
            .ok()?
            .query_row([at], |row| row.get(0))
            .ok()
    }
}

/// The first moment at which the clock here shows `shown`, or the first one
/// after it when the clock jumps over that.
fn on_the_clock(shown: i64, zone: &impl Zone) -> Option<i64> {
    // The rules just before and just after any change on that day.
    let offsets = [
        zone.offset(shown - DAY - HOUR)?,
        zone.offset(shown + DAY + HOUR)?,
    ];
    // Clocks change by whole minutes, and by less than three hours.
    (0..=180).find_map(|later| {
        offsets
            .iter()
            .map(|offset| (shown + later * MINUTE - offset, *offset))
            .filter(|&(at, offset)| zone.offset(at) == Some(offset))
            .map(|(at, _)| at)
            .min()
    })
}
