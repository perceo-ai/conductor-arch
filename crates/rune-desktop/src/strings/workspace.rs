//! The workspace screen: its panes and the bar across the top of each.

pub const LOADING: &str = "Loading workspace…";
pub const ARCHIVED_DETAIL: &str =
    "Its files, branch and chats are still here. Restore it to open it again.";

pub const MOVE_TO_OTHER_SIDE: &str = "Move to the other side";
pub const STACK_PANES: &str = "Stack the panes";
pub const PANES_SIDE_BY_SIDE: &str = "Put the panes side by side";
pub const CLOSE_PANE: &str = "Close pane";

pub const OPEN_PULL_REQUEST: &str = "Open pull request";

pub const DROP_HERE: &str = "Show here";
pub const DROP_SPLIT_RIGHT: &str = "Split right";
pub const DROP_SPLIT_DOWN: &str = "Split down";

pub const CHATS_LOADING: &str = "Loading chats…";
pub const CHATS_FAILED: &str = "The chats could not be read";
pub const NO_CHATS: &str = "No chats yet";
pub const NO_CHATS_DETAIL: &str = "Start one to give an agent something to do.";
/// Stand-in copy, gone when the chat timeline lands.
pub const CHAT_STAND_IN: &str = "The chat is coming to the new Archductor app.";
/// Stand-in copy, gone when the workbench lands.
pub const PANELS_STAND_IN: &str = "Changes, files and the terminal go here.";

/// The heading when the route names a workspace that is archived.
#[must_use]
pub fn archived_title(workspace: &str) -> String {
    format!("{workspace} is archived")
}

/// What a screen reader calls a pane. `focused` is said only in a split,
/// where it tells the two apart.
#[must_use]
pub fn pane_label(workspace: &str, focused: bool) -> String {
    if focused {
        format!("{workspace} workspace, focused pane")
    } else {
        format!("{workspace} workspace")
    }
}

#[must_use]
pub fn branch_label(branch: &str) -> String {
    format!("Branch {branch}")
}

/// The grip: a menu when pressed, a drag when dragged.
#[must_use]
pub fn arrange_label(workspace: &str) -> String {
    format!("Move or close the {workspace} pane")
}

#[must_use]
pub fn close_label(workspace: &str) -> String {
    format!("Close the {workspace} pane")
}

#[must_use]
pub fn open_label(workspace: &str) -> String {
    format!("Open {workspace} in…")
}
