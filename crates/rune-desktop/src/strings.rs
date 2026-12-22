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

/// The window's own controls, drawn by the app on Windows and Linux.
pub mod window {
    pub const CONTROLS: &str = "Window controls";
    pub const MINIMIZE: &str = "Minimize";
    pub const MAXIMIZE: &str = "Maximize";
    /// The maximize button's name while the window is maximized.
    pub const RESTORE: &str = "Restore";
    pub const CLOSE: &str = "Close";
}

/// Opening things outside the app, and what goes wrong when it does.
pub mod os {
    use crate::os::Platform;
    use crate::os::editors::Editor;
    use crate::os::github::GithubError;
    use crate::os::open::{LocalAction, Opener};

    pub const SELECT_FOLDER: &str = "Select folder";
    pub const LINK_REFUSED: &str = "That link was not opened. Archductor only opens web links, email links and files in the workspace.";

    /// An editor's name. Product names keep their own capitals.
    #[must_use]
    pub const fn editor(editor: Editor) -> &'static str {
        match editor {
            Editor::Cursor => "Cursor",
            Editor::VsCode => "VS Code",
        }
    }

    /// What this platform calls its file manager.
    #[must_use]
    pub const fn file_manager(platform: Platform) -> &'static str {
        match platform {
            Platform::MacOs => "Finder",
            Platform::Windows => "File Explorer",
            Platform::Linux => "file manager",
        }
    }

    /// A menu item for one way of opening a path: "Open in Finder".
    #[must_use]
    pub fn opener(opener: Opener, platform: Platform) -> String {
        match opener {
            Opener::FileManager => format!("Open in {}", file_manager(platform)),
            Opener::DefaultApp => "Open in default app".to_owned(),
            Opener::Reveal => format!("Show in {}", file_manager(platform)),
            Opener::Editor(which) => format!("Open in {}", editor(which)),
        }
    }

    /// Why a local-only action is off while another machine is connected.
    #[must_use]
    pub fn needs_this_computer(action: LocalAction, machine: &str) -> String {
        let what = match action {
            LocalAction::OpenPath => "Opening this",
            LocalAction::OpenInEditor => "Opening this in an editor",
            LocalAction::RevealPath => "Showing this in the file manager",
            LocalAction::ListGithubWork => "Listing GitHub issues and pull requests",
        };
        format!(
            "{what} needs the files on this computer, but Archductor is connected to {machine}. \
             Switch to this machine in Settings to use it."
        )
    }

    #[must_use]
    pub fn path_missing(path: &str) -> String {
        format!("{path} is no longer there, so it was not opened.")
    }

    #[must_use]
    pub fn editor_not_installed(which: Editor) -> String {
        let name = editor(which);
        let command = which.spec().command;
        format!(
            "{name} was not found. Install it, or add its `{command}` command to your path, then try again."
        )
    }

    #[must_use]
    pub fn editor_not_started(which: Editor, reason: &str) -> String {
        format!("{} did not start: {reason}", editor(which))
    }

    /// `action` is the menu item that failed: "Open in Finder".
    #[must_use]
    pub fn not_opened(action: &str, reason: &str) -> String {
        format!("{action} did not work: {reason}")
    }

    #[must_use]
    pub fn link_not_opened(reason: &str) -> String {
        format!("The link was not opened: {reason}")
    }

    #[must_use]
    pub fn folder_picker_unavailable(reason: &str) -> String {
        format!("The folder picker could not be shown ({reason}). Type the path instead.")
    }

    /// GitHub's command-line tool is missing.
    pub const GITHUB_TOOL_MISSING: &str =
        "GitHub's command-line tool was not found. Install it from cli.github.com, then try again.";

    pub const GITHUB_UNREADABLE: &str =
        "GitHub sent an answer this version of Archductor does not understand.";

    /// Why a list from GitHub could not be loaded.
    #[must_use]
    pub fn github_problem(error: &GithubError) -> String {
        match error {
            GithubError::NotInstalled => GITHUB_TOOL_MISSING.to_owned(),
            GithubError::Failed { detail } => format!("GitHub could not be reached: {detail}"),
            GithubError::Unreadable => GITHUB_UNREADABLE.to_owned(),
        }
    }
}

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
