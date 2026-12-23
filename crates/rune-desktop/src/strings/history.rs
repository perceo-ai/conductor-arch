//! The History page.

use crate::domain::Stage;

pub const TITLE: &str = "History";
pub const DETAIL: &str = "Every workspace, archived ones included";
pub const FILTER: &str = "Show";
pub const ALL: &str = "All";
pub const ACTIVE: &str = "Active";
pub const ARCHIVED: &str = "Archived";
pub const LIST: &str = "Workspaces";

pub const LOADING: &str = "Loading workspaces…";
pub const NO_WORKSPACES: &str = "No workspaces yet";
pub const NO_WORKSPACES_DETAIL: &str =
    "Workspaces you create show up here and stay after you archive them.";
pub const NO_ACTIVE: &str = "No active workspaces";
pub const NO_ACTIVE_DETAIL: &str = "Everything here is archived. Restore one to pick it back up.";
pub const NO_ARCHIVED: &str = "No archived workspaces";
pub const NO_ARCHIVED_DETAIL: &str = "A workspace you archive waits here until you restore it.";

/// The line under a workspace's name: `conductor · work/helix · Review`.
#[must_use]
pub fn meta(repository: &str, branch: &str, stage: Stage) -> String {
    format!(
        "{repository} \u{b7} {branch} \u{b7} {}",
        super::workspaces::stage(stage)
    )
}

/// What a screen reader calls the Restore button on one row.
#[must_use]
pub fn restore(title: &str) -> String {
    format!("Restore {title}")
}
