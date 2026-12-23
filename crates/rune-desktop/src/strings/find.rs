//! Find in chat.

pub const LABEL: &str = "Find in chat";
pub const PREVIOUS: &str = "Previous match";
pub const NEXT: &str = "Next match";
pub const CLOSE: &str = "Close find";
pub const BAR: &str = "Find";
pub const SEARCHING: &str = "Searching…";
pub const NO_RESULTS: &str = "No results";

/// Where the reader is among the matches. `current` counts from zero.
#[must_use]
pub fn count(current: Option<usize>, total: usize, searching: bool) -> String {
    let Some(current) = current.filter(|_| total > 0) else {
        return if searching { SEARCHING } else { NO_RESULTS }.to_owned();
    };
    if searching {
        format!("{} of {total}, searching…", current + 1)
    } else {
        format!("{} of {total}", current + 1)
    }
}

/// What is said aloud when the match on show changes.
#[must_use]
pub fn announce(current: usize, total: usize, snippet: &str) -> String {
    if snippet.is_empty() {
        format!("Match {} of {total}", current + 1)
    } else {
        format!("Match {} of {total}: {snippet}", current + 1)
    }
}

/// The chat's history could not be read to search it.
#[must_use]
pub fn failed(reason: &str) -> String {
    format!("This chat could not be searched: {reason}")
}
