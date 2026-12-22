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

    /// Shown when preferences could not be written to disk.
    #[must_use]
    pub fn prefs_not_saved(reason: &str) -> String {
        format!("Your layout could not be saved: {reason}")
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

/// The terminal dock: the Setup and Run consoles and the terminals.
pub mod terminal {
    use crate::screens::workspace::terminal::{Availability, Runnable, ScriptKind};

    pub const DOCK: &str = "Terminal dock";
    pub const TABS: &str = "Terminal dock tabs";
    pub const SETUP: &str = "Setup";
    pub const RUN: &str = "Run";
    pub const NEW_TERMINAL: &str = "New terminal";
    pub const TERMINAL_LIMIT: &str = "Close a terminal to open another";
    pub const COLLAPSE: &str = "Collapse terminal dock";
    pub const EXPAND: &str = "Expand terminal dock";
    pub const DISMISS: &str = "Dismiss";

    pub const SETUP_SCRIPT: &str = "Setup script";
    pub const RUN_SCRIPT: &str = "Run script";
    pub const RUNNING: &str = "Running";
    pub const RUNNING_HELP: &str = "The run script is running";
    pub const RUN_SETUP: &str = "Run setup";
    pub const START_RUN: &str = "Start run";
    pub const STOP_RUN: &str = "Stop run";
    pub const STARTING: &str = "Starting…";
    pub const STOPPING: &str = "Stopping…";
    pub const ADD_PROMPT_TO_CHAT: &str = "Add prompt to chat";
    pub const RUN_STOPPED: &str = "Run script stopped";
    pub const OPEN_A_CHAT_FIRST: &str = "Open a chat to add this prompt to";
    pub const LOADING: &str = "Loading…";
    pub const RUN_OUTPUT: &str = "Run script output";
    pub const SCRIPTS: &str = "Configured run scripts";
    pub const DEFAULT_SCRIPT: &str = "Default";
    pub const SETUP_HINT: &str =
        "No setup script yet. An agent can write one from this prompt:";
    pub const RUN_HINT: &str =
        "No run script output yet. An agent can write a run script from this prompt:";
    pub const NO_PROMPT: &str = "Nothing to show yet";

    pub const LOCAL: &str = "This machine";
    pub const LOCAL_AND_CLOUD: &str = "This machine and cloud";
    pub const CLOUD_ONLY: &str = "Cloud only";
    pub const NOWHERE: &str = "Unavailable";
    pub const STARTS_BY_DEFAULT: &str = "Starts with Start run";
    pub const RUNS_HERE: &str = "Can run on this machine";
    pub const NOT_HERE: &str = "Cannot run on this machine";

    pub const TERMINAL_STARTING: &str = "Starting terminal…";
    pub const LEAVE_HINT: &str = "Shift+Escape moves focus out of the terminal";
    pub const KEEP_OPEN: &str = "Keep open";
    pub const CLOSE_TERMINAL: &str = "Close terminal";
    pub const SHELL_ENDED: &str = "The shell has ended. Close this terminal or open a new one.";

    /// The name of a terminal tab: "Terminal 2".
    #[must_use]
    pub fn terminal(number: usize) -> String {
        format!("Terminal {number}")
    }

    /// The label of a terminal tab's close button.
    #[must_use]
    pub fn close(number: usize) -> String {
        format!("Close terminal {number}")
    }

    /// The question before closing a terminal whose shell is running.
    #[must_use]
    pub fn confirm_close(number: usize) -> String {
        format!("Close terminal {number}? Anything running in it will stop.")
    }

    /// Shown where the screen would be when the shell did not start.
    #[must_use]
    pub fn start_failed_terminal(reason: &str) -> String {
        format!("The terminal could not start: {reason}")
    }

    /// The line under a screen whose shell has ended.
    #[must_use]
    pub fn exited(code: Option<i32>) -> String {
        match code {
            Some(0) | None => "The shell has ended".to_owned(),
            Some(code) => format!("The shell ended with an error (exit code {code})"),
        }
    }

    #[must_use]
    pub fn processes_outlived(number: usize) -> String {
        format!("Terminal {number} closed, but something it started is still running.")
    }

    #[must_use]
    pub fn close_failed(number: usize, reason: &str) -> String {
        format!("Terminal {number} could not be stopped: {reason}")
    }

    #[must_use]
    pub const fn heading(kind: ScriptKind) -> &'static str {
        match kind {
            ScriptKind::Setup => SETUP_SCRIPT,
            ScriptKind::Run => RUN_SCRIPT,
        }
    }

    #[must_use]
    pub const fn start(kind: ScriptKind) -> &'static str {
        match kind {
            ScriptKind::Setup => RUN_SETUP,
            ScriptKind::Run => START_RUN,
        }
    }

    #[must_use]
    pub const fn hint(kind: ScriptKind) -> &'static str {
        match kind {
            ScriptKind::Setup => SETUP_HINT,
            ScriptKind::Run => RUN_HINT,
        }
    }

    #[must_use]
    pub const fn started(kind: ScriptKind) -> &'static str {
        match kind {
            ScriptKind::Setup => "Setup script started",
            ScriptKind::Run => "Run script started",
        }
    }

    #[must_use]
    pub fn start_failed(kind: ScriptKind, reason: &str) -> String {
        match kind {
            ScriptKind::Setup => format!("The setup script could not start: {reason}"),
            ScriptKind::Run => format!("The run script could not start: {reason}"),
        }
    }

    #[must_use]
    pub fn stop_failed(reason: &str) -> String {
        format!("The run script could not be stopped: {reason}")
    }

    #[must_use]
    pub const fn prompt_added(kind: ScriptKind) -> &'static str {
        match kind {
            ScriptKind::Setup => "Setup script prompt added to the chat",
            ScriptKind::Run => "Run script prompt added to the chat",
        }
    }

    #[must_use]
    pub fn prompt_not_added(reason: &str) -> String {
        format!("The prompt could not be added to the chat: {reason}")
    }

    #[must_use]
    pub fn prompt_unavailable(reason: &str) -> String {
        format!("The prompt could not be read: {reason}")
    }

    #[must_use]
    pub const fn availability(availability: Availability) -> &'static str {
        match availability {
            Availability::Local => LOCAL,
            Availability::LocalAndCloud => LOCAL_AND_CLOUD,
            Availability::CloudOnly => CLOUD_ONLY,
            Availability::Nowhere => NOWHERE,
        }
    }

    /// Why a configured script can or cannot be started from here.
    #[must_use]
    pub fn runnable(runnable: &Runnable) -> &str {
        match runnable {
            Runnable::Default => STARTS_BY_DEFAULT,
            Runnable::Here => RUNS_HERE,
            Runnable::NotHere(Some(reason)) => reason.as_str(),
            Runnable::NotHere(None) => NOT_HERE,
        }
    }
}
