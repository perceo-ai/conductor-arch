//! Times as people read them: "5m ago". One helper, so no screen formats its
//! own.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use archductor_core::schedules::times::Zone;
use archductor_core::turn_stop::local_utc_offset;
use rune::El;

use super::{Ui, label};
use crate::domain::{Date, parse_timestamp};
use crate::strings::time as copy;
use crate::theme::typography;

/// Seconds since 1970 on this computer's clock.
#[must_use]
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

/// How far this computer's time is ahead of UTC at `at`, both in seconds.
/// Looked up once for each quarter of an hour, which is as fine as clocks
/// change, so that asking again and again costs nothing here.
#[must_use]
pub fn utc_offset(at: i64) -> Option<i64> {
    static KNOWN: Mutex<BTreeMap<i64, i64>> = Mutex::new(BTreeMap::new());
    let quarter = at.div_euclid(15 * 60);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(offset) = known.get(&quarter) {
        return Some(*offset);
    }
    let offset = local_utc_offset(at)?;
    known.insert(quarter, offset);
    Some(offset)
}

/// `tomorrow at 9:00 AM`, for `at` in seconds since 1970.
#[must_use]
pub fn moment(at: i64) -> String {
    copy::moment(at, utc_offset(at).unwrap_or_default(), now())
}

/// The clock of this computer.
pub struct Here;

impl Zone for Here {
    fn offset(&self, at: i64) -> Option<i64> {
        utc_offset(at)
    }
}

/// A time the daemon sent, as the words for how long ago it was: for copy
/// that has a time inside it, such as a menu row.
#[must_use]
pub fn ago(value: &str) -> String {
    copy::relative(value, now())
}

/// A time the daemon sent, shown as how long ago it was. Resting on it
/// shows the date.
#[must_use]
pub fn timestamp(ui: &Ui, value: &str) -> El {
    let text = label(
        &copy::relative(value, now()),
        typography::SMALL,
        ui.theme.text.faint,
    );
    match parse_timestamp(value) {
        Some(then) => text.help(copy::date(Date::from_seconds(then))),
        None => text,
    }
}
