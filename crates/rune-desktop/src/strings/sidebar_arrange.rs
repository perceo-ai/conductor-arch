//! Arranging the sidebar: sections of the person's own, the order of rows,
//! and what is done to several selected workspaces.

pub const SECTION_MENU: &str = "Section actions";
pub const ARRANGE: &str = "Arrange";
pub const MOVE_UP: &str = "Move up";
pub const MOVE_DOWN: &str = "Move down";
pub const MOVE_TO_SECTION: &str = "Move to section";
pub const NEW_SECTION: &str = "New section…";
pub const LEAVE_SECTION: &str = "Back to its repository";
pub const REMOVE_SECTION: &str = "Remove section";
pub const EMPTY_SECTION: &str = "Drag workspaces here";

pub const NEW_SECTION_TITLE: &str = "New section";
pub const NEW_SECTION_CONFIRM: &str = "Create";
pub const RENAME_SECTION_TITLE: &str = "Rename section";
pub const RENAME_SECTION_CONFIRM: &str = "Rename";
pub const SECTION_NAME: &str = "Name";

pub const SELECTED: &str = "Selected";
pub const SELECTION_MENU: &str = "Actions for the selected workspaces";
pub const CLEAR_SELECTION: &str = "Clear selection";
pub const PIN_ALL: &str = "Pin all to top";
pub const UNPIN_ALL: &str = "Unpin all";
pub const ARCHIVE_ALL: &str = "Archive all";
pub const DELETE_ALL: &str = "Delete all…";
pub const DELETE_CONFIRM: &str = "Delete all";
pub const UNDO: &str = "Undo";

fn workspaces(count: usize) -> String {
    super::count(count, "workspace", "workspaces")
}

#[must_use]
pub fn selected(count: usize) -> String {
    format!("{} selected", workspaces(count))
}

/// A row's description while it is selected.
#[must_use]
pub fn with_selected(summary: &str) -> String {
    format!("{SELECTED} \u{b7} {summary}")
}

#[must_use]
pub fn archived(count: usize) -> String {
    format!("Archived {}", workspaces(count))
}

#[must_use]
pub fn delete_title(count: usize) -> String {
    format!("Delete {}?", workspaces(count))
}

#[must_use]
pub fn delete_detail(names: &[String]) -> String {
    format!(
        "{}. Their files are removed from disk, uncommitted changes included, and their \
         local branches are deleted. Anything pushed to the remote is kept.",
        names.join(", ")
    )
}

#[must_use]
pub fn archive_failed(refused: usize, of: usize) -> String {
    format!("Couldn't archive {refused} of {}", workspaces(of))
}

#[must_use]
pub fn restore_failed(refused: usize, of: usize) -> String {
    format!("Couldn't restore {refused} of {}", workspaces(of))
}

#[must_use]
pub fn delete_failed(refused: usize, of: usize) -> String {
    format!("Couldn't delete {refused} of {}", workspaces(of))
}

/// One refusal in the list of them.
#[must_use]
pub fn refused(workspace: &str, reason: &str) -> String {
    format!("{workspace}: {reason}")
}
