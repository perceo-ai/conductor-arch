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

/// The left sidebar.
pub mod sidebar {
    use crate::domain::{Activity, GitState, GitStateKind};

    pub const LABEL: &str = "Sidebar";
    pub const DASHBOARD: &str = "Dashboard";
    pub const ATTENTION: &str = "Attention";
    pub const HISTORY: &str = "History";
    pub const SETTINGS: &str = "Settings";
    pub const ACHIEVEMENTS: &str = "Achievements";

    pub const FILTER_PLACEHOLDER: &str = "Filter";
    pub const FILTER_LABEL: &str = "Filter Archductors and workspaces";
    pub const CLEAR_FILTER: &str = "Clear filter";

    pub const ARCHDUCTORS: &str = "Archductors";
    pub const NEW_ARCHDUCTOR: &str = "New Archductor";
    pub const NO_ARCHDUCTORS: &str = "No Archductors yet";
    pub const WATCH_PAUSED: &str = "Paused";
    pub const WATCH_PAUSED_HELP: &str = "Watch updates are paused";
    pub const WATCHING_NOTHING: &str = "Not watching anything";
    pub const ARCHDUCTOR_NEEDS_YOU: &str = "A chat it watches is waiting for you";

    pub const WORKSPACES: &str = "Workspaces";
    pub const ADD_REPOSITORY: &str = "Add repository";
    pub const NEW_WORKSPACE: &str = "New workspace";
    pub const NO_REPOSITORIES: &str = "No repositories yet";
    pub const NO_MATCHES: &str = "Nothing matches the filter";
    pub const LOADING: &str = "Loading workspaces…";

    pub const AWAITING_INPUT: &str = "An agent is waiting for your answer";
    pub const PINNED: &str = "Pinned";

    /// Lines added and removed in a workspace: `+12 −3`.
    #[must_use]
    pub fn diff_stat(additions: usize, deletions: usize) -> String {
        format!("+{additions} \u{2212}{deletions}")
    }

    /// Everything a workspace row's glyphs say, as one sentence for the
    /// tooltip and for screen readers.
    #[must_use]
    pub fn workspace_summary(
        git: GitState,
        awaiting_input: bool,
        running: Option<Activity>,
    ) -> String {
        let waiting = awaiting_input.then(|| AWAITING_INPUT.to_owned());
        let running = running.map(activity);
        let parts: Vec<String> = std::iter::once(git_state(git))
            .chain(waiting)
            .chain(running)
            .collect();
        parts.join(" \u{b7} ")
    }

    /// What an Archductor row's badge says.
    #[must_use]
    pub fn archductor_summary(paused: bool, targets: usize, needs_input: bool) -> String {
        let watch = if paused {
            WATCH_PAUSED_HELP.to_owned()
        } else if targets == 0 {
            WATCHING_NOTHING.to_owned()
        } else {
            watching(targets)
        };
        if needs_input {
            format!("{watch} \u{b7} {ARCHDUCTOR_NEEDS_YOU}")
        } else {
            watch
        }
    }

    /// The tooltip on an Archductor's watch count.
    #[must_use]
    pub fn watching(targets: usize) -> String {
        format!("Watching {targets}")
    }

    /// The tooltip on a workspace row's activity dot.
    #[must_use]
    pub fn activity(activity: Activity) -> String {
        let agents = (activity.agent_sessions > 0)
            .then(|| super::count(activity.agent_sessions, "agent session", "agent sessions"));
        let run = activity.run_script.then(|| "run script".to_owned());
        let parts: Vec<String> = agents.into_iter().chain(run).collect();
        format!("{} running", parts.join(" and "))
    }

    /// What the glyph at the start of a workspace row means.
    #[must_use]
    pub fn git_state(state: GitState) -> String {
        let number = state.pull_request.unwrap_or_default();
        let title = match state.kind {
            GitStateKind::NoChanges => "No changes".to_owned(),
            GitStateKind::NoPullRequest => "No pull request yet".to_owned(),
            GitStateKind::Uncommitted => "Uncommitted changes".to_owned(),
            GitStateKind::Unpushed => "Unpushed commits".to_owned(),
            GitStateKind::ChecksRunning => "Checks running".to_owned(),
            GitStateKind::ChecksFailed => "Checks failing".to_owned(),
            GitStateKind::ChecksUnknown => match state.counts {
                Some(counts) if counts.skipped == counts.total => "Checks skipped".to_owned(),
                Some(_) => "Checks inconclusive".to_owned(),
                None => "No checks reported".to_owned(),
            },
            GitStateKind::BehindBase => "Behind base".to_owned(),
            GitStateKind::Ready => "Checks passed".to_owned(),
            GitStateKind::Merged => format!("Pull request #{number} merged"),
            GitStateKind::Closed => format!("Pull request #{number} closed"),
        };
        match state
            .counts
            .map(check_counts)
            .filter(|detail| !detail.is_empty())
        {
            Some(detail) => format!("{title} · {detail}"),
            None => title,
        }
    }

    /// `19/20 passed, 1 failed`.
    fn check_counts(counts: archductor_core::github_pr::PullRequestCheckCounts) -> String {
        let ran = counts.total - counts.skipped;
        let mut parts = Vec::new();
        if ran > 0 {
            parts.push(format!("{}/{ran} passed", counts.passed));
        }
        if counts.failed > 0 {
            parts.push(format!("{} failed", counts.failed));
        }
        if counts.pending > 0 {
            parts.push(format!("{} running", counts.pending));
        }
        if counts.skipped > 0 {
            parts.push(format!("{} skipped", counts.skipped));
        }
        parts.join(", ")
    }

    #[cfg(test)]
    mod tests {
        use super::{activity, git_state};
        use crate::domain::{Activity, GitState, GitStateKind};
        use archductor_core::github_pr::PullRequestCheckCounts;

        #[test]
        fn activity_names_what_is_running() {
            let both = Activity {
                agent_sessions: 2,
                run_script: true,
            };
            assert_eq!(activity(both), "2 agent sessions and run script running");
            let one = Activity {
                agent_sessions: 1,
                run_script: false,
            };
            assert_eq!(activity(one), "1 agent session running");
        }

        #[test]
        fn check_states_carry_their_counts() {
            let state = GitState {
                kind: GitStateKind::ChecksFailed,
                pull_request: Some(4),
                counts: Some(PullRequestCheckCounts {
                    total: 20,
                    passed: 19,
                    failed: 1,
                    pending: 0,
                    skipped: 0,
                }),
            };
            assert_eq!(git_state(state), "Checks failing · 19/20 passed, 1 failed");
            let merged = GitState {
                kind: GitStateKind::Merged,
                pull_request: Some(4),
                counts: None,
            };
            assert_eq!(git_state(merged), "Pull request #4 merged");
        }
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

/// The workspace's smaller panels (PARITY.md WP-19), one module each.
pub mod checkpoints;
pub mod context;
pub mod panels;
pub mod processes;
pub mod summary;
pub mod timeline;
pub mod todos;
