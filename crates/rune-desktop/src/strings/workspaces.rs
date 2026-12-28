//! Words for a workspace wherever it is listed: its stage, its menu, and
//! what archiving, restoring, renaming and deleting it say.

use crate::domain::Stage;

pub const NEEDS_YOU: &str = "Needs you";
pub const RUNNING: &str = "Running";
pub const REVIEW: &str = "Review";
pub const READY: &str = "Ready";
pub const ARCHIVED: &str = "Archived";

/// The one name for each stage: column titles, History and screen readers
/// all use it.
#[must_use]
pub const fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::NeedsYou => NEEDS_YOU,
        Stage::Running => RUNNING,
        Stage::Review => REVIEW,
        Stage::Ready => READY,
        Stage::Archived => ARCHIVED,
    }
}

/// Short facts about one workspace, read as one line.
#[must_use]
pub fn joined(parts: &[String]) -> String {
    parts.join(" \u{b7} ")
}

pub const OPEN: &str = "Open";
pub const PIN: &str = "Pin to top";
pub const UNPIN: &str = "Unpin";
pub const RENAME: &str = "Rename…";
pub const ARCHIVE: &str = "Archive";
pub const RESTORE: &str = "Restore";
pub const DELETE: &str = "Delete";
pub const UNDO: &str = "Undo";
/// The menu item: it asks before it acts, so it ends in an ellipsis.
pub const DELETE_ITEM: &str = "Delete…";

pub const NEW_NAME: &str = "New name";
pub const RENAME_CONFIRM: &str = "Rename";
/// Asked only when something would be cut short.
pub const ARCHIVE_DETAIL: &str = "Something is still running in it, or an agent waits for your \
     answer. Archiving stops that, and restoring the workspace does not start it again. Its files, \
     branch and chats stay.";

pub const STILL_ARCHIVING_DETAIL: &str = "You can restore it once that is done.";

#[must_use]
pub fn still_archiving(title: &str) -> String {
    format!("{title} is still being archived")
}

pub const ARCHIVE_FAILED: &str = "Couldn't archive the workspace";
pub const RESTORE_FAILED: &str = "Couldn't restore the workspace";
pub const RENAME_FAILED: &str = "Couldn't rename the workspace";
pub const DELETE_FAILED: &str = "Couldn't delete the workspace";

/// What a screen reader calls a workspace's menu button.
#[must_use]
pub fn actions_for(title: &str) -> String {
    format!("Actions for {title}")
}

#[must_use]
pub fn rename_title(title: &str) -> String {
    format!("Rename {title}")
}

#[must_use]
pub fn archive_title(title: &str) -> String {
    format!("Archive {title}?")
}

#[must_use]
pub fn delete_title(title: &str) -> String {
    format!("Delete {title}?")
}

#[must_use]
pub fn delete_detail(branch: &str) -> String {
    format!(
        "This removes its files from disk, uncommitted changes included, and deletes the \
         local branch {branch}. Anything already pushed is kept."
    )
}

#[must_use]
pub fn archived(title: &str) -> String {
    format!("Archived {title}")
}

#[must_use]
pub fn restored(title: &str) -> String {
    format!("Restored {title}")
}

#[must_use]
pub fn renamed(title: &str) -> String {
    format!("Renamed to {title}")
}

/// The service answers once the workspace is marked; its files go a moment
/// later.
#[must_use]
pub fn deleting(title: &str) -> String {
    format!("Deleting {title}")
}

/// Lines added, as the count beside a workspace: `+12`.
#[must_use]
pub fn additions(lines: usize) -> String {
    format!("+{lines}")
}

/// Lines removed: `−3`.
#[must_use]
pub fn deletions(lines: usize) -> String {
    format!("\u{2212}{lines}")
}

/// The two counts as a screen reader says them.
#[must_use]
pub fn diff_summary(additions: usize, deletions: usize) -> String {
    format!(
        "{} added, {} removed",
        super::count(additions, "line", "lines"),
        deletions
    )
}

#[must_use]
pub fn todos(open: usize) -> String {
    super::count(open, "todo", "todos")
}
