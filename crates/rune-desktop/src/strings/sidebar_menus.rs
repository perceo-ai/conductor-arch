//! What the sidebar's menus offer, what it asks before acting, and what it
//! says when the background service refuses.
//!
//! One rule for menu items: an ellipsis when choosing the item opens a
//! dialog, none when it acts at once.

pub const WORKSPACE_MENU: &str = "Workspace actions";
pub const OPEN: &str = "Open";
pub const OPEN_SPLIT_RIGHT: &str = "Open in split right";
pub const OPEN_SPLIT_DOWN: &str = "Open in split down";
pub const COPY_HERE: &str = "Copy to this computer";
pub const PIN: &str = "Pin to top";
pub const UNPIN: &str = "Unpin";
pub const RENAME: &str = "Rename…";
pub const DUPLICATE: &str = "Duplicate…";
pub const ARCHIVE: &str = "Archive…";
pub const RESTORE: &str = "Restore";
pub const DELETE: &str = "Delete…";
pub const OPEN_IN: &str = "Open in";
pub const TRANSFER: &str = "Move to another machine";

pub const REPOSITORY_MENU: &str = "Repository actions";
pub const NEW_WORKSPACE: &str = "New workspace…";
pub const REMOVE_REPOSITORY: &str = "Remove repository…";
pub const COLLAPSE: &str = "Collapse";
pub const EXPAND: &str = "Expand";

pub const ARCHDUCTOR_MENU: &str = "Archductor actions";
pub const EDIT_TARGETS: &str = "Edit targets…";
pub const PAUSE_WATCH: &str = "Pause watch updates";
pub const RESUME_WATCH: &str = "Resume watch updates";

pub const RENAME_TITLE: &str = "Rename workspace";
pub const RENAME_ARCHDUCTOR_TITLE: &str = "Rename Archductor";
pub const NEW_NAME: &str = "New name";
pub const RENAME_CONFIRM: &str = "Rename";
pub const DUPLICATE_TITLE: &str = "Duplicate workspace";
pub const DUPLICATE_NAME: &str = "Name of the copy";
pub const DUPLICATE_CONFIRM: &str = "Duplicate";
pub const ARCHIVE_DETAIL: &str = "It leaves the sidebar. Its files, branch and chats stay \
    on disk, and you can restore it from the history page.";
pub const ARCHIVE_CONFIRM: &str = "Archive";
pub const DELETE_CONFIRM: &str = "Delete";
pub const REMOVE_REPOSITORY_DETAIL: &str = "Archductor forgets the repository and its \
    workspaces. Files on disk are left alone.";
pub const REMOVE_CONFIRM: &str = "Remove";
pub const DELETE_ARCHDUCTOR_DETAIL: &str = "Its chat is closed and its target list is \
    dropped. The workspaces and chats it watched are not touched.";

pub const RENAME_FAILED: &str = "Couldn't rename the workspace";
pub const DUPLICATE_FAILED: &str = "Couldn't duplicate the workspace";
pub const ARCHIVE_FAILED: &str = "Couldn't archive the workspace";
pub const RESTORE_FAILED: &str = "Couldn't restore the workspace";
pub const DELETE_FAILED: &str = "Couldn't delete the workspace";
pub const REMOVE_REPOSITORY_FAILED: &str = "Couldn't remove the repository";
pub const ARCHDUCTOR_RENAME_FAILED: &str = "Couldn't rename the Archductor";
pub const ARCHDUCTOR_WATCH_FAILED: &str = "Couldn't change watch updates";
pub const ARCHDUCTOR_DELETE_FAILED: &str = "Couldn't delete the Archductor";

/// Said when a sidebar control belongs to a part of the app that has not
/// been rebuilt yet. Goes away with the last stand-in.
pub const NOT_REBUILT: &str = "That part of Archductor hasn't been rebuilt yet";

/// The menu item that moves a workspace to another machine.
#[must_use]
pub fn transfer_to(machine: &str) -> String {
    format!("Transfer to {machine}…")
}

/// The toast after a workspace is archived.
#[must_use]
pub fn archived(workspace: &str) -> String {
    format!("Archived {workspace}")
}

/// The name a duplicate starts with.
#[must_use]
pub fn copy_name(workspace: &str) -> String {
    format!("{workspace}-copy")
}

#[must_use]
pub fn archive_title(workspace: &str) -> String {
    format!("Archive {workspace}?")
}

#[must_use]
pub fn delete_title(name: &str) -> String {
    format!("Delete {name}?")
}

/// What deleting a workspace removes. `branch` is empty when it is not
/// known.
#[must_use]
pub fn delete_detail(branch: &str) -> String {
    let branch = if branch.is_empty() {
        "its local branch is".to_owned()
    } else {
        format!("the local branch {branch} is")
    };
    format!(
        "Its files are removed from disk, uncommitted changes included, and {branch} \
         deleted. Anything pushed to the remote is kept."
    )
}

#[must_use]
pub fn remove_repository_title(repository: &str) -> String {
    format!("Remove {repository}?")
}

#[cfg(test)]
mod tests {
    use super::delete_detail;

    #[test]
    fn deleting_names_the_branch_when_it_is_known() {
        assert!(delete_detail("work/helix").contains("the local branch work/helix is deleted"));
        assert!(delete_detail("").contains("and its local branch is deleted"));
    }
}
