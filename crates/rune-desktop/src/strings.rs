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

/// The diff view, wherever it is shown.
pub mod diff {
    use crate::strings::count;

    /// The whole diff, as a keyboard stop.
    pub const VIEW: &str = "Diff";
    pub const LIST: &str = "Changed lines by file";
    pub const NO_NEWLINE: &str = "No newline at end of file";
    pub const EXPAND_FILE: &str = "Show this file's changes";
    pub const COLLAPSE_FILE: &str = "Hide this file's changes";
    pub const COMMENT_LINE: &str = "Comment on this line";

    pub const ADDED: &str = "Added";
    pub const DELETED: &str = "Deleted";
    pub const RENAMED: &str = "Renamed";
    pub const COPIED: &str = "Copied";
    pub const MODIFIED: &str = "Modified";

    pub const BINARY_FILE: &str = "Binary file, not shown";
    pub const MOVED_UNCHANGED: &str = "Moved without changes";
    pub const MODE_CHANGED: &str = "Only the file's permissions changed";
    pub const EMPTY_FILE: &str = "Empty file";
    pub const NO_LINES_CHANGED: &str = "No lines changed";

    pub const COPY_LINES: &str = "Copy lines";
    pub const COPY_LINES_HELP: &str = "Copy the selected lines with their + and \u{2212} signs";
    pub const CLEAR_SELECTION: &str = "Clear selection";

    /// What a screen reader says for one line, so added and removed lines
    /// are told apart without colour.
    #[must_use]
    pub fn added_line(number: u32, text: &str) -> String {
        format!("Added, line {number}: {text}")
    }

    #[must_use]
    pub fn removed_line(number: u32, text: &str) -> String {
        format!("Removed, line {number}: {text}")
    }

    #[must_use]
    pub fn unchanged_line(number: u32, text: &str) -> String {
        format!("Unchanged, line {number}: {text}")
    }

    /// `3 added, 1 removed`.
    #[must_use]
    pub fn line_counts(added: usize, removed: usize) -> String {
        format!("{added} added, {removed} removed")
    }

    /// A file header, read aloud.
    #[must_use]
    pub fn file_summary(
        path: &str,
        renamed_from: Option<&str>,
        added: usize,
        removed: usize,
    ) -> String {
        let counts = line_counts(added, removed);
        match renamed_from {
            Some(old) => format!("{path}, renamed from {old}, {counts}"),
            None => format!("{path}, {counts}"),
        }
    }

    #[must_use]
    pub fn unchanged_lines(lines: u32) -> String {
        count(lines as usize, "unchanged line", "unchanged lines")
    }

    #[must_use]
    pub fn unchanged_lines_before(lines: u32, hunk: &str) -> String {
        format!("{}, then {hunk}", unchanged_lines(lines))
    }

    #[must_use]
    pub fn show_hidden_lines(lines: u32) -> String {
        format!(
            "Show {}",
            count(lines as usize, "hidden line", "hidden lines")
        )
    }

    #[must_use]
    pub fn show_more_above(lines: u32) -> String {
        format!(
            "Show {} above",
            count(lines as usize, "more line", "more lines")
        )
    }

    #[must_use]
    pub fn show_more_below(lines: u32) -> String {
        format!(
            "Show {} below",
            count(lines as usize, "more line", "more lines")
        )
    }

    #[must_use]
    pub fn show_all_lines(lines: u32) -> String {
        // Starts with the words on the button, so asking for it by what
        // it shows finds it.
        format!("{}, show all", unchanged_lines(lines))
    }

    #[must_use]
    pub fn lines_selected(lines: usize) -> String {
        count(lines, "line selected", "lines selected")
    }

    /// Shown above a diff the background service cut short.
    #[must_use]
    pub fn truncated(limit_bytes: u64) -> String {
        format!(
            "This diff is too large to show in full. Only the first {} is here; open the file to see the rest.",
            super::bytes(limit_bytes)
        )
    }

    /// Who made a commit and when: `Ada Example · Tue Dec 1 10:00:00 2026`.
    #[must_use]
    pub fn commit_byline(author: &str, date: &str) -> String {
        match (author.is_empty(), date.is_empty()) {
            (false, false) => format!("{author} \u{b7} {date}"),
            (false, true) => author.to_owned(),
            (true, _) => date.to_owned(),
        }
    }
}

/// The Changes panel of a workspace.
pub mod changes {
    use archductor_core::archcar::protocol::WorkspaceChangeScope;

    use crate::domain::changes::{ChangedFile, LineCounts, Staging};
    use crate::domain::commits::{Commit, short_sha};
    use crate::strings::count;

    pub const TITLE: &str = "Changes";
    pub const FILES: &str = "Changed files";
    pub const SCOPE: &str = "Which changes to list";
    pub const ALL: &str = "All changes";
    pub const UNCOMMITTED: &str = "Uncommitted changes";
    pub const RECENT_COMMITS: &str = "Recent commits";
    pub const OPEN_COMMIT: &str = "Open the whole commit";

    pub const LOADING: &str = "Loading changes…";
    pub const NONE_ON_BRANCH: &str = "No changes on this branch yet";
    pub const NONE_UNCOMMITTED: &str = "Nothing uncommitted";
    pub const NONE_IN_COMMIT: &str = "This commit changed no files";
    pub const FAILED: &str = "Couldn't load the changes";

    pub const BINARY: &str = "Binary";
    pub const UNTRACKED: &str = "Untracked";
    pub const STAGED: &str = "Staged";
    pub const PARTLY_STAGED: &str = "Partly staged";

    /// The one name for a scope: in the picker, on a file's diff, anywhere.
    #[must_use]
    pub fn scope(scope: &WorkspaceChangeScope) -> String {
        match scope {
            WorkspaceChangeScope::All => ALL.to_owned(),
            WorkspaceChangeScope::Uncommitted => UNCOMMITTED.to_owned(),
            WorkspaceChangeScope::Commit { sha } => commit(sha),
        }
    }

    /// `Commit c7fec7f`.
    #[must_use]
    pub fn commit(sha: &str) -> String {
        format!("Commit {}", short_sha(sha))
    }

    /// A commit in the scope picker: `c7fec7f Add jitter to retry backoff`.
    #[must_use]
    pub fn commit_option(commit: &Commit) -> String {
        format!("{} {}", commit.short_sha(), commit.subject)
            .trim()
            .to_owned()
    }

    /// What the list says when the scope has no files.
    #[must_use]
    pub const fn none(scope: &WorkspaceChangeScope) -> &'static str {
        match scope {
            WorkspaceChangeScope::All => NONE_ON_BRANCH,
            WorkspaceChangeScope::Uncommitted => NONE_UNCOMMITTED,
            WorkspaceChangeScope::Commit { .. } => NONE_IN_COMMIT,
        }
    }

    /// The label on a file that is not simply modified, if it needs one.
    #[must_use]
    pub const fn staging(staging: Staging) -> Option<&'static str> {
        match staging {
            Staging::Plain => None,
            Staging::Untracked => Some(UNTRACKED),
            Staging::Staged => Some(STAGED),
            Staging::PartlyStaged => Some(PARTLY_STAGED),
        }
    }

    /// Lines added to a file: `+3`.
    #[must_use]
    pub fn added(lines: usize) -> String {
        format!("+{lines}")
    }

    /// Lines removed from a file: `−1`.
    #[must_use]
    pub fn removed(lines: usize) -> String {
        format!("\u{2212}{lines}")
    }

    /// Everything a row says, as one sentence for screen readers and the
    /// tooltip: `src/lib.rs, 3 added, 1 removed, untracked`.
    #[must_use]
    pub fn file_summary(file: &ChangedFile) -> String {
        let counts = match file.counts {
            LineCounts::Text { added, removed } => super::diff::line_counts(added, removed),
            LineCounts::Binary => BINARY.to_lowercase(),
        };
        match staging(file.staging) {
            Some(label) => format!("{}, {counts}, {}", file.path, label.to_lowercase()),
            None => format!("{}, {counts}", file.path),
        }
    }

    /// The count beside the title: `4 files`.
    #[must_use]
    pub fn file_count(files: usize) -> String {
        count(files, "file", "files")
    }
}

/// A file's diff or a whole commit, opened from the Changes panel.
pub mod diff_viewer {
    pub const LABEL: &str = "Diff";
    pub const NOTHING_OPEN: &str = "No file open";
    pub const NOTHING_OPEN_DETAIL: &str = "Choose a file in Changes to see what changed in it.";
    pub const LOADING: &str = "Loading diff…";
    pub const NO_DIFF: &str = "No changes to show";
    pub const NO_DIFF_DETAIL: &str = "This file is the same on both sides of the comparison.";
    pub const FAILED: &str = "Couldn't load this diff";
    pub const CLOSE: &str = "Close";
}

/// A size in the largest unit that keeps it a small number: `200 KB`.
#[must_use]
pub fn bytes(bytes: u64) -> String {
    const KB: u64 = 1000;
    const MB: u64 = KB * 1000;
    if bytes >= MB {
        format!("{} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{} KB", bytes / KB)
    } else {
        count(
            usize::try_from(bytes).unwrap_or(usize::MAX),
            "byte",
            "bytes",
        )
    }
}
