//! Words the workspace's smaller panels share: their names, and what each
//! says while it reads, when a read fails, and on its buttons.

pub const TABS: &str = "Workspace panels";
pub const SUMMARY: &str = "Summary";
pub const TODOS: &str = "Todos";
pub const CHECKPOINTS: &str = "Checkpoints";
pub const PROCESSES: &str = "Processes";
pub const TIMELINE: &str = "Timeline";
pub const CONTEXT: &str = "Context";

pub const LOADING: &str = "Loading…";
pub const TRY_AGAIN: &str = "Try again";
pub const NOT_READ: &str = "This could not be read";
pub const REMOVE: &str = "Remove";

/// A list that is on screen could not be read again, so it may be out of
/// date.
#[must_use]
pub fn stale(reason: &str) -> String {
    format!("This may be out of date. {reason}")
}
