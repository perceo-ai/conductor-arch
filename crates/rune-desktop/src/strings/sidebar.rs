//! The left sidebar: pages, the machine switcher, Archductors, repositories
//! and their workspaces, and what the menus and cards on its rows say.

use crate::domain::{Activity, GitState, GitStateKind};

pub const LABEL: &str = "Sidebar";
pub const DASHBOARD: &str = "Dashboard";
pub const ATTENTION: &str = "Attention";
pub const HISTORY: &str = "History";
pub const SETTINGS: &str = "Settings";
pub const ACHIEVEMENTS: &str = "Achievements";
pub const USAGE: &str = "Usage";
pub const SCHEDULES: &str = "Schedules";

/// The row that opens the search over workspaces, Archductors and commands.
pub const SEARCH: &str = "Search";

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
pub const LOADING: &str = "Loading workspaces…";

pub const AWAITING_INPUT: &str = "An agent is waiting for your answer";
pub const HAS_A_QUESTION: &str = "An agent has a question for you";
pub const HAS_A_PLAN: &str = "A plan is ready for your approval";
pub const WANTS_PERMISSION: &str = "An agent asks for your permission";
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
    waiting: Option<&str>,
    running: Option<Activity>,
) -> String {
    let pinned = pinned.then(|| PINNED.to_owned());
    let waiting = waiting.map(str::to_owned);
    let running = running.filter(|running| running.at_work()).map(activity);
    let parts: Vec<String> = std::iter::once(git_state(git))
        .chain(waiting)
        .chain(running)
        .chain(pinned)
        .collect();
    parts.join(" \u{b7} ")
}

/// A workspace row's description when one of its chats has a message that
/// was typed and not sent.
#[must_use]
pub fn with_unsent(summary: &str) -> String {
    format!("{summary} \u{b7} {}", super::chat_tabs::UNSENT)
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

/// What is at work in a workspace, for its row's description. Only asked
/// for a workspace with something at work.
#[must_use]
pub fn activity(activity: Activity) -> String {
    let agents = (activity.agents_at_work > 0)
        .then(|| super::count(activity.agents_at_work, "agent session", "agent sessions"));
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
        .map(|counts| counts.label())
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

#[cfg(test)]
mod tests {
    use super::{activity, git_state};
    use crate::domain::{Activity, GitState, GitStateKind};
    use archductor_core::github_pr::PullRequestCheckCounts;

    #[test]
    fn activity_names_what_is_running() {
        // Three are alive; the parked one is not running anything.
        let both = Activity {
            agent_sessions: 3,
            agents_at_work: 2,
            run_script: true,
        };
        assert_eq!(activity(both), "2 agent sessions and run script running");
        let one = Activity {
            agent_sessions: 1,
            agents_at_work: 1,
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
                cancelled: 0,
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
