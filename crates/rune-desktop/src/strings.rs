//! Every user-facing string, in one place, so copy is reviewed in one place.
//!
//! Rules (see `docs/rune/QUALITY.md`, "UI copy"):
//! - Sentence case for labels, buttons, menu items, tooltips and messages.
//! - Title Case only for proper nouns and product names: Archductor,
//!   Archductors, Claude, GitHub.
//! - One word per thing: "workspace", "repository", "chat", "pull request".
//! - No developer jargon: no RPC names, no enum names, no raw error codes.
//!
//! Screens add a `pub mod <screen>` here for their own copy.

/// The product.
pub const APP_NAME: &str = "Archductor";

/// Formats a count with its noun: `1 agent session`, `3 agent sessions`.
#[must_use]
pub fn count(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}

/// The window chrome and anything not owned by one screen.
pub mod shell {
    pub const BACK: &str = "Back";
    pub const FORWARD: &str = "Forward";
    pub const HIDE_SIDEBAR: &str = "Hide sidebar";
    pub const SHOW_SIDEBAR: &str = "Show sidebar";
}

/// What this device remembers, when reading or writing it goes wrong.
pub mod prefs {
    use crate::settings::LoadReport;

    pub const NEWER_VERSION: &str = "Your settings were saved by a newer version of Archductor. \
         Changes you make now will not be kept.";

    /// Shown when settings could not be written to disk.
    #[must_use]
    pub fn not_saved(reason: &str) -> String {
        format!("Your settings could not be saved: {reason}")
    }

    /// What to tell the person about how reading their settings went, if
    /// there is anything to tell.
    #[must_use]
    pub fn load_problem(report: &LoadReport) -> Option<String> {
        match report {
            LoadReport::NotStored
            | LoadReport::Fresh
            | LoadReport::Current
            | LoadReport::Migrated { .. } => None,
            LoadReport::Damaged { kept } => Some(format!(
                "Your settings file could not be read, so Archductor started with its \
                 defaults. The old file was kept as {}.",
                kept.display()
            )),
            LoadReport::DamagedInPlace { path } => Some(format!(
                "Your settings file could not be read, so Archductor started with its \
                 defaults. Changes you make now will not be kept. Fix or remove {}.",
                path.display()
            )),
            LoadReport::Newer { .. } => Some(NEWER_VERSION.to_owned()),
            LoadReport::Unreadable { path, reason } => Some(format!(
                "Your settings could not be opened, so changes you make now will not be \
                 kept. {}: {reason}",
                path.display()
            )),
        }
    }
}

// Window chrome and operating-system copy (WP-28) lives in `strings/`.
pub mod os;
pub mod window;

/// The connection to a machine's background service.
///
/// One word per thing: the computer in front of the person is "this
/// computer", anything the app connects to is a "machine", and the process
/// it talks to there is "Archductor's background service".
pub mod connection {
    pub const CONNECTING: &str = "Connecting…";
    pub const UNREACHABLE_TITLE: &str = "Can't reach Archductor's background service";
    pub const RETRY: &str = "Try again";
    pub const THIS_MACHINE: &str = "This machine";
    pub const LOST: &str = "Reconnecting to Archductor's background service…";
    pub const NO_LIVE_UPDATES: &str =
        "Live updates are off. Restart Archductor to turn them back on.";

    pub const NOT_ANSWERING: &str = "Archductor's background service isn't answering";
    pub const TIMED_OUT: &str = "Archductor's background service took too long to answer";
    pub const BUSY: &str = "Archductor's background service is busy. Try again in a moment";
    pub const SERVICE_NOT_STARTED: &str = "Archductor's background service is installed but hasn't started. Open settings to restart it";
    pub const WRONG_TOKEN: &str = "That machine didn't accept the access token";
    pub const NOT_UNDERSTOOD: &str =
        "The background service sent an answer this version doesn't understand. Update Archductor";
    pub const SWITCHED: &str = "You switched machines before this finished";
    pub const PINNED: &str =
        "This window was started for one machine only, so it can't switch to another";
    pub const UNKNOWN_MACHINE: &str = "That machine is no longer saved";
    pub const MACHINES_NOT_SAVED: &str = "Your saved machines couldn't be read or changed";
    pub const ADDRESS_EMPTY: &str = "Enter the machine's address";
    pub const TOKEN_NEEDED: &str = "Enter the machine's access token";
    pub const NAME_NEEDED: &str = "Enter a name";

    pub const SSH_UNKNOWN_HOST: &str = "This computer hasn't connected to that machine over SSH \
        before. Connect to it once from a terminal to accept its key, then try again";
    pub const SSH_KEY_REFUSED: &str =
        "That machine didn't accept your SSH key. Add your key to it, then try again";
    pub const SSH_PROGRAM_MISSING: &str = "Connected over SSH, but couldn't find Archductor on \
        that machine. Add the full path to it at the end of the address";
    pub const SSH_NOT_INSTALLED: &str = "SSH isn't installed on this computer";
    pub const SSH_FAILED: &str = "Couldn't connect to that machine over SSH";

    /// The line under the title when the service cannot be reached.
    #[must_use]
    pub fn unreachable_detail(reason: &str) -> String {
        format!("{reason}. Archductor will keep trying.")
    }

    /// The sidebar's line while the connection to `machine` is down.
    #[must_use]
    pub fn reconnecting_to(machine: &str) -> String {
        format!("Reconnecting to {machine}…")
    }

    /// Shown when choosing another machine did not work.
    #[must_use]
    pub fn switch_failed(reason: &str) -> String {
        format!("Couldn't switch machine. {reason}.")
    }

    #[must_use]
    pub fn bad_port(port: &str) -> String {
        format!("“{port}” isn't a port number")
    }
}

// The sidebar (WP-06): rows, then its menus and prompts, then its cards.
pub mod sidebar;
pub mod sidebar_menus;
pub mod sidebar_peeks;

/// Commands: their names in the palette, the shortcut list and the menu
/// bar, and what their confirmations and failures say.
pub mod commands {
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

    pub const NAVIGATE_BACK: &str = "Back";
    pub const NAVIGATE_FORWARD: &str = "Forward";
    pub const GO_TO_DASHBOARD: &str = "Go to dashboard";
    pub const GO_TO_ATTENTION: &str = "Go to attention";
    pub const GO_TO_HISTORY: &str = "Go to history";
    pub const GO_TO_ACHIEVEMENTS: &str = "Go to achievements";
    pub const NEXT_WORKSPACE: &str = "Next workspace";
    pub const PREVIOUS_WORKSPACE: &str = "Previous workspace";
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
    pub const FILTER_SIDEBAR: &str = "Filter workspaces";
    pub const TOGGLE_RIGHT_PANEL: &str = "Toggle right panel";
    pub const TOGGLE_TERMINAL: &str = "Toggle terminal";
    pub const EDIT_LAYOUT: &str = "Edit layout";
    pub const NEXT_PANEL: &str = "Next panel";
    pub const PREVIOUS_PANEL: &str = "Previous panel";
    pub const SHOW_CHANGES: &str = "Show changes";
    pub const SHOW_FILES: &str = "Show files";
    pub const SHOW_CHECKS: &str = "Show checks";
    pub const SHOW_SUMMARY: &str = "Show summary";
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
}

/// The command palette.
pub mod palette {
    pub const TITLE: &str = "Command palette";
    pub const PLACEHOLDER: &str = "Search commands and workspaces";
    pub const INPUT_LABEL: &str = "Search commands and workspaces";
    pub const RESULTS: &str = "Results";
    pub const NO_MATCHES: &str = "No matches";
    /// What an Archductor's row says it is.
    pub const ARCHDUCTOR: &str = "Archductor";

    /// The hint of something run from the palette earlier.
    #[must_use]
    pub fn recent(hint: &str) -> String {
        format!("Recent · {hint}")
    }

    /// What a screen reader says for a row: its name, then where it belongs.
    #[must_use]
    pub fn option(title: &str, hint: &str) -> String {
        format!("{title}, {hint}")
    }
}

/// The keyboard shortcut list and the hints shown while Alt is held.
pub mod shortcuts {
    pub const TITLE: &str = "Keyboard shortcuts";
    pub const CLOSE: &str = "Close";
    pub const UNASSIGNED: &str = "No shortcut";
    /// A command's alternative shortcuts, read aloud.
    #[must_use]
    pub fn alternatives(keys: &[String]) -> String {
        keys.join(" or ")
    }

    /// `key` is the Alt key as this platform draws it.
    #[must_use]
    pub fn hold_for_hints(key: &str) -> String {
        format!("Hold {key} to see shortcuts on the controls they belong to.")
    }

    /// A hint's accessible name: the command and its keys.
    #[must_use]
    pub fn hint(command: &str, keys: &str) -> String {
        format!("{command}: {keys}")
    }
}

/// Screens that are registered but not built yet.
pub mod placeholder {
    pub const NOT_BUILT: &str = "This screen is not built yet";

    /// The line naming what will go here.
    #[must_use]
    pub fn detail(screen: &str) -> String {
        format!("{screen} is coming to the new Archductor app.")
    }
}

/// Dialogs and prompts.
pub mod dialog {
    pub const CLOSE: &str = "Close";
    pub const CANCEL: &str = "Cancel";
}

/// Toasts. These are what a screen reader says in place of the icon.
pub mod toast {
    pub const INFO: &str = "Note";
    pub const SUCCESS: &str = "Done";
    pub const WARNING: &str = "Warning";
    pub const ERROR: &str = "Error";
    pub const DISMISS: &str = "Dismiss";
}

/// How long ago something happened. The one formatter for the whole app.
pub mod time {
    use crate::domain::{Age, Date, parse_timestamp};

    pub const JUST_NOW: &str = "Just now";

    /// `Just now`, `5m ago`, `3h ago`, `2d ago`, then the date.
    #[must_use]
    pub fn age(age: Age) -> String {
        match age {
            Age::JustNow => JUST_NOW.to_owned(),
            Age::Minutes(n) => format!("{n}m ago"),
            Age::Hours(n) => format!("{n}h ago"),
            Age::Days(n) => format!("{n}d ago"),
            Age::On(day) => date(day),
        }
    }

    /// `2026-03-04`: sorts as text and reads the same everywhere.
    #[must_use]
    pub fn date(day: Date) -> String {
        format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
    }

    /// A time the daemon sent, as people read it at `now` (seconds since
    /// 1970). Text that is not a time is shown as it came.
    #[must_use]
    pub fn relative(value: &str, now: i64) -> String {
        parse_timestamp(value).map_or_else(|| value.to_owned(), |then| age(Age::between(then, now)))
    }

    #[cfg(test)]
    mod tests {
        use super::relative;

        const NOW: i64 = 1_766_400_000;

        #[test]
        fn reads_seconds_and_rfc_3339_the_same_way() {
            assert_eq!(relative("1766399990", NOW), "Just now");
            assert_eq!(relative("1766399700", NOW), "5m ago");
            assert_eq!(relative("1766389200", NOW), "3h ago");
            assert_eq!(relative("2025-12-20T10:40:00Z", NOW), "2d ago");
            assert_eq!(relative("2025-12-01T00:00:00Z", NOW), "2025-12-01");
            assert_eq!(relative("1766400600", NOW), "Just now");
        }

        #[test]
        fn text_that_is_not_a_time_is_shown_as_it_came() {
            assert_eq!(relative("soon", NOW), "soon");
        }
    }
}

/// The component gallery: a developer page, not reachable from the app's
/// own navigation.
pub mod gallery {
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
    pub const DIALOG_DETAIL: &str =
        "A workspace is its own copy of the repository on its own branch.";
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
    pub const DELETE_DETAIL: &str =
        "Commits that are not pushed will be lost. This cannot be undone.";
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
    pub const SYNC_FAILED: &str =
        "The merge has conflicts in 2 files. Resolve them, then sync again.";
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
}

pub mod terminal;
