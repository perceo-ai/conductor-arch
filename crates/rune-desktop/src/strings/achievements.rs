//! The Achievements page. The tier names are not here: they are
//! `archductor_core::achievements::TIER_NAMES`, which the CLI prints too.

pub const TITLE: &str = "Achievements";
/// What a screen reader calls the tab strip.
pub const VIEWS: &str = "Achievements views";
pub const TAB_ACHIEVEMENTS: &str = "Achievements";
pub const TAB_DISCOVERY: &str = "Discovery";

pub const RESCAN: &str = "Rescan";
pub const SCANNING: &str = "Scanning…";
pub const TRY_AGAIN: &str = "Try again";

pub const LOAD_FAILED: &str = "Couldn't load achievements";
pub const STILL_SHOWING: &str = "Still showing what was read before.";
pub const READING_TITLE: &str = "Reading your history…";
pub const READING_DETAIL: &str = "Achievements are worked out from what you have already done.";

/// What a screen reader calls the three numbers at the top.
pub const SCORE: &str = "Score";
pub const UNLOCKED: &str = "Unlocked";
pub const TIERS_EARNED: &str = "Tiers earned";
pub const NAMES_DISCOVERED: &str = "Names discovered";

pub const SHOW_LOCKED: &str = "Show locked";
pub const LOCKED: &str = "Locked";
pub const WHAT_COUNTS: &str = "What counts";
pub const NOTHING_UNLOCKED: &str = "Nothing unlocked yet";
pub const NOTHING_UNLOCKED_DETAIL: &str =
    "Switch on locked achievements to see what there is to earn.";

pub const DISCOVERY_NOTE: &str =
    "Archductor names new workspaces after Linux distributions. These are the ones you have met.";
/// What a screen reader calls the list of names.
pub const NAMES: &str = "Workspace names";
pub const DISCOVERED: &str = "Discovered";
pub const NOT_DISCOVERED: &str = "Not yet discovered";

/// A whole number with thousands separators: `12,480`.
#[must_use]
pub fn number(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value < 0 {
        grouped.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// `3/12`: how many of how many.
#[must_use]
pub fn out_of(have: usize, total: usize) -> String {
    format!("{have}/{total}")
}

/// What a screen reader says for one number of the score: `Unlocked 3/12`.
#[must_use]
pub fn stat(name: &str, value: &str) -> String {
    format!("{name} {value}")
}

/// Where a count stands against the next tier: `40 / 100`, or `1,200 ·
/// maxed` once the top tier is earned.
#[must_use]
pub fn progress(value: i64, next: Option<i64>) -> String {
    match next {
        Some(next) => format!("{} / {}", number(value), number(next)),
        None => format!("{} · maxed", number(value)),
    }
}

/// What a screen reader calls a card's progress bar.
#[must_use]
pub fn progress_of(achievement: &str) -> String {
    format!("{achievement} progress")
}

/// One rung of a card's ladder: `Gold 100`, and whether it is earned.
#[must_use]
pub fn rung(tier: &str, threshold: i64, earned: bool) -> String {
    let rung = format!("{tier} {}", number(threshold));
    if earned {
        format!("{rung}, earned")
    } else {
        rung
    }
}

/// The note under the cards while secrets remain.
#[must_use]
pub fn secrets_hidden(count: usize) -> String {
    if count == 1 {
        "1 secret achievement is still hidden. It reveals itself when something goes wrong."
            .to_owned()
    } else {
        format!(
            "{count} secret achievements are still hidden. They reveal themselves when something goes wrong."
        )
    }
}

/// A name not met yet, as question marks: long enough to hint at the name,
/// short enough not to give its length away.
#[must_use]
pub fn undiscovered(name: &str) -> String {
    "?".repeat(name.chars().count().clamp(1, 8))
}

#[cfg(test)]
mod tests {
    use super::{number, progress, rung, secrets_hidden, undiscovered};

    #[test]
    fn numbers_are_grouped_in_thousands() {
        assert_eq!(number(0), "0");
        assert_eq!(number(999), "999");
        assert_eq!(number(1000), "1,000");
        assert_eq!(number(12_480), "12,480");
        assert_eq!(number(1_234_567), "1,234,567");
        assert_eq!(number(-4200), "-4,200");
    }

    #[test]
    fn progress_names_the_next_tier_or_says_there_is_none() {
        assert_eq!(progress(40, Some(100)), "40 / 100");
        assert_eq!(progress(1200, None), "1,200 · maxed");
        assert_eq!(rung("Gold", 1000, true), "Gold 1,000, earned");
        assert_eq!(rung("Gold", 1000, false), "Gold 1,000");
    }

    #[test]
    fn the_secret_note_agrees_with_its_count() {
        assert!(secrets_hidden(1).starts_with("1 secret achievement is"));
        assert!(secrets_hidden(3).starts_with("3 secret achievements are"));
    }

    #[test]
    fn an_unmet_name_is_at_most_eight_question_marks() {
        assert_eq!(undiscovered("arch"), "????");
        assert_eq!(undiscovered("elementary-os"), "????????");
    }
}
