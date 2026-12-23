//! The left sidebar: pages, the machine switcher, Archductors, repositories
//! and their workspaces, and what the menus and cards on its rows say.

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
/// The group for workspaces whose repository the service no longer lists.
pub const OTHER_WORKSPACES: &str = "Other workspaces";
pub const RESIZE: &str = "Resize sidebar";

/// Lines added and removed in a workspace: `+12 −3`.
#[must_use]
pub fn diff_stat(additions: usize, deletions: usize) -> String {
    format!("+{additions} \u{2212}{deletions}")
}

/// Lines added, as a workspace row shows them: `+12`.
#[must_use]
pub fn additions(lines: usize) -> String {
    format!("+{lines}")
}

/// Lines removed, as a workspace row shows them: `−3`.
#[must_use]
pub fn deletions(lines: usize) -> String {
    format!("\u{2212}{lines}")
}

/// Everything a workspace row's glyphs say, as one sentence for the
/// tooltip and for screen readers.
#[must_use]
pub fn workspace_summary(
    git: GitState,
    pinned: bool,
    awaiting_input: bool,
    running: Option<Activity>,
) -> String {
    let pinned = pinned.then(|| PINNED.to_owned());
    let waiting = awaiting_input.then(|| AWAITING_INPUT.to_owned());
    let running = running.map(activity);
    let parts: Vec<String> = std::iter::once(git_state(git))
        .chain(waiting)
        .chain(running)
        .chain(pinned)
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
    let title = git_title(state);
    match state
        .counts
        .map(check_counts)
        .filter(|detail| !detail.is_empty())
    {
        Some(detail) => format!("{title} · {detail}"),
        None => title,
    }
}

/// The state alone, without the tally of checks.
#[must_use]
pub fn git_title(state: GitState) -> String {
    let number = state.pull_request.unwrap_or_default();
    match state.kind {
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
