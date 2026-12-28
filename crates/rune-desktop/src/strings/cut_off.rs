//! The card above the composer of a chat whose turn was cut off.

pub const LABEL: &str = "Turn cut off";
pub const TITLE: &str = "The agent was cut off";
pub const WHY: &str = "It ended before it had finished its turn.";
pub const AGAIN: &str = "It was cut off again soon after it was resumed.";
pub const CONTINUING: &str = "It is about to continue.";
pub const RESUME: &str = "Resume";
pub const FAILED: &str = "The agent could not be resumed";

/// `Resume all 3`, this chat included.
#[must_use]
pub fn resume_all(others: usize) -> String {
    format!("Resume all {}", others + 1)
}
