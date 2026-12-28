//! Commands: their names in the palette, the shortcut list and the menu
//! bar, and what their confirmations and failures say.

pub const GROUP_GENERAL: &str = "General";
pub const GROUP_GO: &str = "Go";
pub const GROUP_VIEW: &str = "View";
pub const GROUP_WORKSPACE: &str = "Workspace";
pub const GROUP_PULL_REQUEST: &str = "Pull request";
pub const GROUP_CHAT: &str = "Chat";
/// The menu bar's first menu, which holds workspace and chat commands.
pub const MENU_FILE: &str = "File";

pub const OPEN_PALETTE: &str = "Command palette";
pub const SHOW_SHORTCUTS: &str = "Keyboard shortcuts";
pub const GO_TO_SETTINGS: &str = "Settings";
pub const ADD_REPOSITORY: &str = "Add repository";
pub const NEW_ARCHDUCTOR: &str = "New Archductor";

pub const NAVIGATE_BACK: &str = "Back";
pub const NAVIGATE_FORWARD: &str = "Forward";
pub const GO_TO_DASHBOARD: &str = "Go to dashboard";
pub const GO_TO_ATTENTION: &str = "Go to attention";
pub const GO_TO_HISTORY: &str = "Go to history";
pub const GO_TO_ACHIEVEMENTS: &str = "Go to achievements";
pub const NEXT_WORKSPACE: &str = "Next workspace";
pub const PREVIOUS_WORKSPACE: &str = "Previous workspace";
pub const NEXT_WAITING_CHAT: &str = "Go to the next chat that needs you";
pub const SWITCH_TO_WORKSPACE_1: &str = "Switch to workspace 1";
pub const SWITCH_TO_WORKSPACE_2: &str = "Switch to workspace 2";
pub const SWITCH_TO_WORKSPACE_3: &str = "Switch to workspace 3";
pub const SWITCH_TO_WORKSPACE_4: &str = "Switch to workspace 4";
pub const SWITCH_TO_WORKSPACE_5: &str = "Switch to workspace 5";
pub const SWITCH_TO_WORKSPACE_6: &str = "Switch to workspace 6";
pub const SWITCH_TO_WORKSPACE_7: &str = "Switch to workspace 7";
pub const SWITCH_TO_WORKSPACE_8: &str = "Switch to workspace 8";
pub const SWITCH_TO_WORKSPACE_9: &str = "Switch to workspace 9";

pub const TOGGLE_SIDEBAR: &str = "Toggle sidebar";
pub const SEARCH_WORKSPACES: &str = "Search workspaces";
pub const TOGGLE_RIGHT_PANEL: &str = "Toggle right panel";
pub const TOGGLE_TERMINAL: &str = "Toggle terminal";
pub const EDIT_LAYOUT: &str = "Edit layout";
pub const SAVE_LAYOUT_AS_NEW: &str = "Save layout as new";
pub const RENAME_LAYOUT: &str = "Rename layout";
pub const DELETE_LAYOUT: &str = "Delete layout";
pub const SET_DEFAULT_LAYOUT: &str = "Set layout as repository default";
pub const NEXT_PANEL: &str = "Next panel";
pub const PREVIOUS_PANEL: &str = "Previous panel";
pub const SHOW_CHANGES: &str = "Show changes";
pub const SHOW_FILES: &str = "Show files";
pub const SHOW_SEARCH: &str = "Search in files";
pub const SHOW_CHECKS: &str = "Show checks";
pub const SHOW_SUMMARY: &str = "Show summary";
pub const SHOW_TODOS: &str = "Show todos";
pub const SHOW_CHECKPOINTS: &str = "Show checkpoints";
pub const SHOW_PROCESSES: &str = "Show processes";
pub const SHOW_TIMELINE: &str = "Show timeline";
pub const SHOW_CONTEXT: &str = "Show context";
pub const SWITCH_THEME: &str = "Switch theme";
pub const NEXT_ACCENT: &str = "Next accent color";
pub const FOCUS_WORKSPACE: &str = "Focus workspace";

pub const NEW_WORKSPACE: &str = "New workspace";
pub const WORKSPACE_ACTIONS: &str = "Workspace actions";
pub const ARCHIVE_WORKSPACE: &str = "Archive workspace";
pub const OPEN_WORKSPACE_FOLDER: &str = "Open workspace folder";
pub const OPEN_WORKSPACE_IN: &str = "Open workspace in…";
pub const COPY_WORKSPACE_LINK: &str = "Copy link";
pub const SAVE_FILE: &str = "Save file";

pub const CREATE_PULL_REQUEST: &str = "Create pull request";
pub const REFRESH_PULL_REQUEST: &str = "Refresh pull request";
pub const MERGE_PULL_REQUEST: &str = "Merge pull request";
pub const PUSH_BRANCH: &str = "Push branch";
pub const OPEN_PULL_REQUEST: &str = "Open pull request on GitHub";
pub const START_REVIEW: &str = "Start review";

pub const NEW_CHAT: &str = "New chat";
pub const CLOSE_CHAT: &str = "Close chat";
pub const FOCUS_COMPOSER: &str = "Focus chat input";
pub const FIND_IN_CHAT: &str = "Find in chat";
pub const SEND_IMMEDIATELY: &str = "Send immediately";
pub const TOGGLE_PLAN_MODE: &str = "Toggle plan mode";
pub const APPROVE_PLAN: &str = "Approve plan";

pub const CANCEL: &str = "Cancel";
pub const ARCHIVE_DETAIL: &str = "It leaves the sidebar. Its chats, branch and files stay, and you can restore it from the history page.";
pub const ARCHIVE_ACTION: &str = "Archive";
pub const MERGE_DETAIL: &str =
    "This merges the pull request on GitHub. It cannot be undone from here.";
pub const MERGE_ACTION: &str = "Merge";
pub const PUSH_DETAIL: &str = "This sends the branch's commits to the remote repository.";
pub const PUSH_ACTION: &str = "Push";

pub const PULL_REQUEST_LINK_COPIED: &str = "Pull request link copied";
pub const WORKSPACE_PATH_COPIED: &str = "Workspace path copied";

pub const ARCHIVE_FAILED: &str = "The workspace could not be archived";
pub const PUSH_FAILED: &str = "The branch could not be pushed";
pub const CREATE_FAILED: &str = "The pull request could not be created";
pub const REFRESH_FAILED: &str = "The pull request could not be refreshed";
pub const MERGE_FAILED: &str = "The pull request could not be merged";

#[must_use]
pub fn archive_title(workspace: &str) -> String {
    format!("Archive {workspace}?")
}

#[must_use]
pub fn merge_title(number: i64) -> String {
    format!("Merge pull request #{number}?")
}

#[must_use]
pub fn push_title(branch: &str) -> String {
    format!("Push {branch}?")
}

/// A failed command, with the reason the background service gave.
#[must_use]
pub fn failed(what: &str, reason: &str) -> String {
    format!("{what}: {reason}")
}
