//! The Attention page: one ranked list of what needs a person, across every
//! workspace.

use archductor_core::attention::AttentionKind;

use super::time;
use crate::domain::Age;

pub const TITLE: &str = "Attention";
/// What a screen reader calls the whole list.
pub const LIST: &str = "What needs you";

pub const REFRESH: &str = "Refresh";
pub const REFRESHING: &str = "Refreshing…";
pub const TRY_AGAIN: &str = "Try again";

/// The three tiers. Every surface (this page, the iOS app) groups by the
/// same cut points and uses the same words.
pub const NEEDS_YOU_NOW: &str = "Needs you now";
pub const WORTH_A_LOOK: &str = "Worth a look";
pub const WHEN_YOU_HAVE_A_MOMENT: &str = "When you have a moment";

pub const NOTHING_TITLE: &str = "Nothing needs you";
pub const NOTHING_DETAIL: &str =
    "Questions, failures and finished work from every workspace show up here.";
pub const CHECKING_TITLE: &str = "Checking…";
pub const CHECKING_DETAIL: &str = "Looking across every workspace.";

pub const REFRESH_FAILED: &str = "Couldn't refresh";
/// Why a row cannot be opened: a background task started without a
/// workspace is listed under its repository's name, and a task whose
/// workspace was deleted still names it.
pub const NO_WORKSPACE: &str =
    "There is no workspace to open. It was deleted, or this ran without one.";

/// What kind of thing a row is. A stalled agent session is alive and
/// mid-turn but silent, and a long quiet tool looks the same, so it is
/// "might be stuck", never "stuck".
#[must_use]
pub const fn kind(kind: AttentionKind) -> &'static str {
    match kind {
        AttentionKind::AgentAsked => "Agent asked a question",
        AttentionKind::SessionFailed => "Agent session failed",
        AttentionKind::Stalled => "Might be stuck",
        AttentionKind::TaskFinished => "Background task finished",
        AttentionKind::ChecksFailed => "Checks failed",
        AttentionKind::PrOpen => "Open pull request",
        AttentionKind::DiffReady => "Diff ready",
        AttentionKind::Idle => "Idle",
    }
}

/// `5m ago` inside a sentence: the age without its leading capital.
fn ago(age: Age) -> String {
    let text = time::age(age);
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

/// `As of 5m ago`: when the daemon worked the list out.
#[must_use]
pub fn as_of(age: Age) -> String {
    format!("As of {}", ago(age))
}

/// Under a failed refresh, when an earlier list is still on show.
#[must_use]
pub fn still_showing(age: Age) -> String {
    format!("Still showing the list from {}.", ago(age))
}

/// `3 items`, said after a tier's name.
#[must_use]
pub fn items(count: usize) -> String {
    super::count(count, "item", "items")
}

/// What a screen reader calls a row: `payments-retry: Which region?`.
#[must_use]
pub fn row(workspace: &str, headline: &str) -> String {
    format!("{workspace}: {headline}")
}

/// The line under a row: its kind, then whatever else there is to say.
#[must_use]
pub fn row_detail(kind_label: &str, detail: Option<&str>, problem: Option<&str>) -> String {
    [Some(kind_label), detail, problem]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::{as_of, row_detail, still_showing};
    use crate::domain::{Age, Date};

    #[test]
    fn ages_read_as_part_of_a_sentence() {
        assert_eq!(as_of(Age::JustNow), "As of just now");
        assert_eq!(as_of(Age::Minutes(5)), "As of 5m ago");
        let day = Date {
            year: 2025,
            month: 12,
            day: 1,
        };
        assert_eq!(as_of(Age::On(day)), "As of 2025-12-01");
        assert_eq!(
            still_showing(Age::Hours(2)),
            "Still showing the list from 2h ago."
        );
    }

    #[test]
    fn a_row_says_its_kind_then_what_else_there_is() {
        assert_eq!(row_detail("Idle", None, None), "Idle");
        assert_eq!(
            row_detail("Checks failed", Some("2 of 12"), Some("Gone.")),
            "Checks failed · 2 of 12 · Gone."
        );
    }
}
