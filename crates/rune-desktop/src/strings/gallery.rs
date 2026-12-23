//! The component gallery: a developer page, not reachable from the app's
//! own navigation.

pub const TITLE: &str = "Components";
pub const DETAIL: &str = "Every shared control, as screens use it";
pub const PAGES: &str = "Gallery pages";
pub const CONTROLS: &str = "Controls";
pub const OVERLAYS: &str = "Overlays";
pub const FEEDBACK: &str = "Feedback";
pub const ICONS: &str = "Icons";
pub const FILE_ICONS: &str = "File icons";
pub const FOLDER_ICONS: &str = "Folder icons";

pub const BUTTONS: &str = "Buttons";
pub const SAVE: &str = "Save changes";
pub const DELETE: &str = "Delete";
pub const MORE: &str = "More actions";
pub const ADD: &str = "Add";
pub const REFRESH: &str = "Refresh";
pub const PIN: &str = "Pin";
pub const WRAP_LINES: &str = "Wrap lines";
pub const LIVE_UPDATES: &str = "Live updates";

pub const CHOICES: &str = "Choices";
pub const LAYOUT: &str = "Layout";
pub const LIST: &str = "List";
pub const BOARD: &str = "Board";
pub const TIMELINE: &str = "Timeline";
pub const DIFF_VIEW: &str = "Diff view";
pub const UNIFIED: &str = "Unified";
pub const SPLIT: &str = "Split";
pub const MODEL: &str = "Model";
pub const MODEL_PLACEHOLDER: &str = "Choose a model";
pub const DENSITY: &str = "Density";
pub const COMPACT: &str = "Compact";
pub const COMFORTABLE: &str = "Comfortable";
pub const SPACIOUS: &str = "Spacious";
pub const MODELS: [(&str, &str); 3] = [
    ("fable", "Claude Fable"),
    ("opus", "Claude Opus"),
    ("sonnet", "Claude Sonnet"),
];

pub const STATUS: &str = "Status";
pub const IDLE: &str = "Idle";
pub const RUNNING: &str = "Running";
pub const READY: &str = "Ready to merge";
pub const NEEDS_REVIEW: &str = "Needs review";
pub const CHECKS_FAILED: &str = "Checks failed";
pub const UPDATED: &str = "Updated";

pub const PANES: &str = "Resizable panes";
pub const RESIZE: &str = "Resize panes";
pub const FILES: &str = "Files";
pub const PREVIEW: &str = "Preview";

pub const MENUS: &str = "Menus";
pub const ACTIONS: &str = "Actions";
pub const WORKSPACE_ACTIONS: &str = "Workspace actions";
pub const RENAME: &str = "Rename…";
pub const DUPLICATE: &str = "Duplicate";
pub const OPEN_IN_EDITOR: &str = "Open in editor";
pub const ARCHIVE: &str = "Archive…";
pub const DANGER_ZONE: &str = "Danger zone";
pub const SHOW_HIDDEN: &str = "Show hidden files";
pub const CONTEXT_HINT: &str = "Right-click or use the menu key";
pub const EDGE_ROW: &str = "Menu at the window edge";

pub const DIALOGS: &str = "Dialogs";
pub const OPEN_DIALOG: &str = "New workspace…";
pub const DIALOG_TITLE: &str = "New workspace";
pub const DIALOG_DETAIL: &str = "A workspace is its own copy of the repository on its own branch.";
pub const NAME: &str = "Name";
pub const BASE_BRANCH: &str = "Base branch";
pub const BRANCHES: [(&str, &str); 3] =
    [("main", "main"), ("release", "release"), ("next", "next")];
pub const CREATE: &str = "Create workspace";
pub const ASK_CONFIRM: &str = "Archive workspace…";
pub const ARCHIVE_TITLE: &str = "Archive payments-retry?";
pub const ARCHIVE_DETAIL: &str =
    "Its chats stop and it leaves the sidebar. You can restore it later.";
pub const ARCHIVE_CONFIRM: &str = "Archive";
pub const ASK_DELETE: &str = "Delete branch…";
pub const DELETE_TITLE: &str = "Delete the branch payments-retry?";
pub const DELETE_DETAIL: &str = "Commits that are not pushed will be lost. This cannot be undone.";
pub const DELETE_CONFIRM: &str = "Delete branch";
pub const ASK_RENAME: &str = "Rename workspace…";
pub const RENAME_TITLE: &str = "Rename workspace";
pub const RENAME_CONFIRM: &str = "Rename";

pub const PEEKS: &str = "Peek card";
pub const PEEK_LABEL: &str = "About payments-retry";
pub const PEEK_DETAIL: &str = "3 files changed, pull request #412 open, checks running";

pub const TOASTS: &str = "Toasts";
pub const SHOW_INFO: &str = "Show a note";
pub const SHOW_SUCCESS: &str = "Show a success";
pub const SHOW_WARNING: &str = "Show a warning";
pub const SHOW_ERROR: &str = "Show an error";
pub const TOAST_INFO: &str = "Copied the branch name";
pub const TOAST_SUCCESS: &str = "Pull request #412 created";
pub const TOAST_WARNING: &str = "This workspace is 12 commits behind main";
pub const TOAST_WARNING_DETAIL: &str = "Update it before you open a pull request.";
pub const TOAST_ERROR: &str = "Could not push the branch";
pub const TOAST_ERROR_DETAIL: &str = "GitHub refused the sign-in. Sign in again, then retry.";
pub const VIEW: &str = "View";

pub const ASYNC: &str = "Long-running actions";
pub const CHECK_TITLE: &str = "Updates";
pub const CHECK_DETAIL: &str = "Archductor 0.18.4 is installed.";
pub const CHECK: &str = "Check for updates";
pub const CHECKING: &str = "Checking…";
pub const UP_TO_DATE: &str = "You have the latest version.";
pub const SYNC_TITLE: &str = "Sync with main";
pub const SYNC: &str = "Sync";
pub const SYNCING: &str = "Syncing…";
pub const SYNC_FAILED: &str = "The merge has conflicts in 2 files. Resolve them, then sync again.";
pub const INSTALL_TITLE: &str = "Command line tool";
pub const INSTALL: &str = "Install";
pub const INSTALLING: &str = "Installing…";

pub const EMPTY: &str = "Empty state";
pub const EMPTY_TITLE: &str = "No workspaces yet";
pub const EMPTY_DETAIL: &str = "A workspace is where an agent works on one task.";
pub const EMPTY_ACTION: &str = "New workspace";

pub const LAST_ACTION: &str = "Last action";
pub const NOTHING_YET: &str = "Nothing yet";

/// What the gallery records when something is chosen, so a test and a
/// person can both see that the control did its job.
#[must_use]
pub fn chose(what: &str) -> String {
    format!("Chose {what}")
}

#[must_use]
pub fn renamed(name: &str) -> String {
    format!("Renamed to {name}")
}
