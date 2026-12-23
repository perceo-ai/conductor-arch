//! The Checkpoints panel.

use super::count;

pub const EMPTY: &str = "No checkpoints yet";
pub const EMPTY_DETAIL: &str =
    "A checkpoint remembers this workspace's files as they are now, so you can come back to them.";
pub const NEW: &str = "Checkpoint message";
pub const PLACEHOLDER: &str = "What is this checkpoint for?";
pub const CREATE: &str = "Create checkpoint";
pub const LIST: &str = "Checkpoints";
pub const COMPARE: &str = "Compare";
pub const HIDE_COMPARISON: &str = "Hide comparison";
pub const RESTORE: &str = "Restore";
pub const DELETE: &str = "Delete checkpoint";
pub const WORKING: &str = "Working…";
pub const NO_MESSAGE: &str = "Checkpoint with no message";

pub const NO_DIFFERENCES: &str = "The files are the same as at this checkpoint.";
pub const CUT_SHORT: &str = "The comparison was cut short because it is too long to show whole.";
pub const COMPARISON: &str = "Comparison with the files now";
pub const ADDED_LINE: &str = "Added";
pub const REMOVED_LINE: &str = "Removed";

pub const RESTORE_TITLE: &str = "Restore this checkpoint?";
pub const RESTORE_CONFIRM: &str = "Discard changes and restore";
pub const DELETE_TITLE: &str = "Delete this checkpoint?";
pub const DELETE_CONFIRM: &str = "Delete";

/// What a comparison's lines beyond the ones drawn come to.
#[must_use]
pub fn more_lines(hidden: usize) -> String {
    format!("{} not shown.", count(hidden, "more line", "more lines"))
}

/// What a screen reader says for one checkpoint's button.
#[must_use]
pub fn action(verb: &str, message: &str) -> String {
    format!("{verb}: {message}")
}

/// What restoring will throw away. `changed_files` is what the workspace
/// has changed since its base, when that is known.
#[must_use]
pub fn restore_detail(message: &str, changed_files: Option<usize>) -> String {
    let lost = "Every change you have not committed will be discarded, and files git does not \
                track yet will be deleted. This cannot be undone.";
    let changed = match changed_files {
        Some(files) if files > 0 => format!(
            " This workspace has {}.",
            count(files, "changed file", "changed files")
        ),
        _ => String::new(),
    };
    format!("The files go back to “{message}”. {lost}{changed}")
}

#[must_use]
pub fn delete_detail(message: &str) -> String {
    format!(
        "“{message}” will be removed from the list. The files in the workspace stay as they are."
    )
}

#[must_use]
pub fn created(message: &str) -> String {
    format!("Created “{message}”.")
}

#[must_use]
pub fn restored(message: &str) -> String {
    format!("Restored “{message}”.")
}

#[must_use]
pub fn deleted(message: &str) -> String {
    format!("Deleted “{message}”.")
}

#[must_use]
pub fn not_created(reason: &str) -> String {
    format!("The checkpoint was not created. {reason}")
}

#[must_use]
pub fn not_restored(reason: &str) -> String {
    format!("The checkpoint was not restored. {reason}")
}

#[must_use]
pub fn not_deleted(reason: &str) -> String {
    format!("The checkpoint was not deleted. {reason}")
}

#[must_use]
pub fn not_compared(reason: &str) -> String {
    format!("The comparison could not be read. {reason}")
}
