//! The machine switcher, and the cards that say more about a sidebar row.

use crate::domain::workspace::PullRequestState;

pub const MACHINES: &str = "Machines";
pub const ADD_MACHINE: &str = "Add machine…";
pub const MANAGE_MACHINES: &str = "Manage machines…";
pub const MACHINES_UNREADABLE: &str = "Your saved machines couldn't be read";
pub const MACHINE_PINNED: &str =
    "Archductor was started for this machine only, so it can't switch to another";

pub const MACHINE_DETAILS: &str = "Machine details";
pub const CONNECTION: &str = "Connection";
pub const ON_THIS_COMPUTER: &str = "Archductor's background service on this computer";
pub const CONNECTION_UNKNOWN: &str = "Address unknown";
pub const PLACE: &str = "Where";
pub const THIS_COMPUTER: &str = "This computer";
pub const REMOTE_MACHINE: &str = "Another machine";

pub const WORKSPACE_DETAILS: &str = "Workspace details";
pub const NEEDS_INPUT: &str = "Needs input";
pub const QUESTION: &str = "Question for you";
pub const PLAN: &str = "Plan to approve";
pub const PERMISSION: &str = "Needs permission";
pub const ACTIVE: &str = "Active";
pub const BRANCH: &str = "Branch";
pub const CHANGES: &str = "Changes";
pub const AGENTS: &str = "Agents";
pub const TASKS: &str = "Tasks";
pub const PULL_REQUEST: &str = "Pull request";
pub const NONE: &str = "None";

pub const REPOSITORY_DETAILS: &str = "Repository details";
pub const REPOSITORY: &str = "Repository";
pub const DEFAULT_BRANCH: &str = "Default branch";
pub const WORKSPACES: &str = "Workspaces";
pub const REMOTE: &str = "Remote";
pub const FOLDER: &str = "Folder";

/// The menu item for a machine found on Tailscale and not saved yet. It
/// opens the add-machine dialog, filled in.
#[must_use]
pub fn connect_nearby(machine: &str, needs_token: bool) -> String {
    if needs_token {
        format!("Connect {machine} (Tailscale, needs its access token)…")
    } else {
        format!("Connect {machine} (Tailscale)…")
    }
}

/// What a screen reader calls the machine switcher.
#[must_use]
pub fn machine_button(machine: &str) -> String {
    format!("Machine: {machine}")
}

/// `4 changed files · +128 −17`, or "None".
#[must_use]
pub fn changes(files: usize, additions: usize, deletions: usize) -> String {
    let files = (files > 0).then(|| super::count(files, "changed file", "changed files"));
    let lines =
        (additions + deletions > 0).then(|| super::sidebar::diff_stat(additions, deletions));
    join(files.into_iter().chain(lines))
}

/// `2 agent sessions`, or "None".
#[must_use]
pub fn agents(sessions: usize) -> String {
    join((sessions > 0).then(|| super::count(sessions, "agent session", "agent sessions")))
}

/// `3 open · 1 blocked`, or "None".
#[must_use]
pub fn tasks(open: usize, blocked: usize) -> String {
    let open = (open > 0).then(|| format!("{open} open"));
    let blocked = (blocked > 0).then(|| format!("{blocked} blocked"));
    join(open.into_iter().chain(blocked))
}

/// `#311 · open`.
#[must_use]
pub fn pull_request(number: i64, state: PullRequestState) -> String {
    let state = match state {
        PullRequestState::Open => "open",
        PullRequestState::Merged => "merged",
        PullRequestState::Closed => "closed",
    };
    format!("#{number} \u{b7} {state}")
}

/// `3 active · 5 total`.
#[must_use]
pub fn workspace_counts(active: usize, total: usize) -> String {
    format!("{active} active \u{b7} {total} total")
}

fn join(parts: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<String> = parts.into_iter().collect();
    if parts.is_empty() {
        NONE.to_owned()
    } else {
        parts.join(" \u{b7} ")
    }
}

#[cfg(test)]
mod tests {
    use super::{agents, changes, pull_request, tasks};
    use crate::domain::workspace::PullRequestState;

    #[test]
    fn facts_read_as_counts_or_none() {
        assert_eq!(changes(4, 128, 17), "4 changed files · +128 −17");
        assert_eq!(changes(0, 3, 0), "+3 −0");
        assert_eq!(changes(0, 0, 0), "None");
        assert_eq!(agents(1), "1 agent session");
        assert_eq!(agents(0), "None");
        assert_eq!(tasks(3, 1), "3 open · 1 blocked");
        assert_eq!(tasks(0, 0), "None");
        assert_eq!(pull_request(311, PullRequestState::Merged), "#311 · merged");
    }
}
