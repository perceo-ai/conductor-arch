//! The Timeline panel.

pub const EMPTY: &str = "Nothing has happened yet";
pub const EMPTY_DETAIL: &str = "What happens to this workspace is listed here, newest first.";
pub const LIST: &str = "Timeline";

pub const WORKSPACE: &str = "Workspace";
pub const SESSION: &str = "Agent session";
pub const TASK: &str = "Task";
pub const PULL_REQUEST: &str = "Pull request";
pub const BRANCH: &str = "Branch";
pub const COMMIT: &str = "Commit";
pub const CHANGES: &str = "Changes";
pub const CHECKS: &str = "Checks";
pub const CHECKPOINT: &str = "Checkpoint";
pub const OTHER: &str = "Event";

/// What a screen reader says for one event.
#[must_use]
pub fn row(area: &str, summary: &str) -> String {
    format!("{area}: {summary}")
}
