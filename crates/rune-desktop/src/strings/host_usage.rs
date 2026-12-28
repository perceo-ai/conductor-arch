//! The usage card: how much of each agent's plan is used.

pub const TITLE: &str = "Plan limits";
pub const DETAIL: &str = "How much of each agent's plan this machine has used.";
pub const EMPTY_TITLE: &str = "No agents to report on";
pub const EMPTY_DETAIL: &str = "Sign in to an agent on this machine to see its plan usage here.";
pub const NO_USAGE: &str = "No usage available.";
pub const NO_WINDOW: &str = "No active limit window.";
pub const RESETTING_NOW: &str = "Resetting now";
pub const ACCOUNT: &str = "Account";

/// A meter's value in words: what a screen reader says for the bar.
#[must_use]
pub fn percent_used(percent: i64) -> String {
    format!("{percent} percent used")
}

/// The same value as shown beside the bar.
#[must_use]
pub fn percent_used_short(percent: i64) -> String {
    format!("{percent}% used")
}

/// What a meter is called to a screen reader.
#[must_use]
pub fn meter_label(agent: &str, meter: &str) -> String {
    format!("{agent} {meter} usage")
}

#[must_use]
pub fn out_of_room(meter: &str) -> String {
    format!("Out of room on {}.", meter.to_lowercase())
}

#[must_use]
pub fn left(percent: i64, meter: &str) -> String {
    format!("{percent}% left on {}.", meter.to_lowercase())
}

#[must_use]
pub fn on_track(percent: i64, meter: &str) -> String {
    format!("On track. {percent}% left on {}.", meter.to_lowercase())
}

/// When a limit window starts again, as time from now: "Resets in 4h 12m".
#[must_use]
pub fn resets_in(seconds: i64) -> String {
    let minutes = seconds / 60;
    let (days, hours, minutes) = (minutes / 1440, (minutes / 60) % 24, minutes % 60);
    if days > 0 {
        format!("Resets in {days}d {hours}h")
    } else if hours > 0 {
        format!("Resets in {hours}h {minutes}m")
    } else if minutes > 0 {
        format!("Resets in {minutes}m")
    } else {
        "Resets in under a minute".to_owned()
    }
}

/// The button that opens an agent's own usage page.
#[must_use]
pub fn open_usage(agent: &str) -> String {
    format!("Open {agent} usage")
}
