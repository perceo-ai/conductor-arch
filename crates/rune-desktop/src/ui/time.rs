//! Times as people read them: "5m ago". One helper, so no screen formats its
//! own.

use std::time::{SystemTime, UNIX_EPOCH};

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
