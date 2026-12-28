//! One workspace's facts, typed from the daemon's summary.

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::archcar::protocol::ArchcarWorkspaceSummary;
use archductor_core::github_pr::PullRequestCheckCounts;
use archductor_core::workspace_start::WorkspacePreparing;

use super::chat::AskKind;
use super::ids::{ChatId, WorkspaceId};

/// Where a workspace is in its life. The daemon sends this as a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lifecycle {
    Active,
    /// Hidden from the sidebar; record, branch and worktree remain.
    Archived,
    /// Being removed from disk. Hidden from every listing.
    Deleting,
    /// A status this build does not know. Treated as active.
    Other,
}

impl Lifecycle {
    #[must_use]
    pub fn parse(status: &str) -> Self {
        match status {
            "active" => Self::Active,
            "archived" => Self::Archived,
            "deleting" => Self::Deleting,
            _ => Self::Other,
        }
    }

    /// Whether the sidebar lists a workspace in this state.
    #[must_use]
    pub const fn in_sidebar(self) -> bool {
        matches!(self, Self::Active | Self::Other)
    }
}

/// A pull request's state on GitHub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PullRequestState {
    Open,
    Merged,
    Closed,
}

impl PullRequestState {
    /// An unrecognised or missing state reads as open, as the daemon assumes.
    #[must_use]
    pub fn parse(state: Option<&str>) -> Self {
        match state.map(str::to_ascii_lowercase).as_deref() {
            Some("merged") => Self::Merged,
            Some("closed") => Self::Closed,
            _ => Self::Open,
        }
    }
}

/// The rolled-up result of a pull request's checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckVerdict {
    Passed,
    Failed,
    Running,
    /// No checks, only skipped ones, or a vocabulary this build does not know.
    Unknown,
}

impl CheckVerdict {
    #[must_use]
    pub fn parse(checks: Option<&str>) -> Self {
        match checks.map(str::to_ascii_lowercase).as_deref() {
            Some("success" | "passed" | "passing" | "pass") => Self::Passed,
            Some("failing" | "failed" | "failure" | "error") => Self::Failed,
            Some("pending" | "running" | "queued") => Self::Running,
            _ => Self::Unknown,
        }
    }
}

/// A workspace's pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullRequest {
    pub number: i64,
    pub state: PullRequestState,
    pub checks: CheckVerdict,
    pub counts: Option<PullRequestCheckCounts>,
}

/// What is live in a workspace.
///
/// Alive is not at work. The daemon counts an agent session for as long as
/// its process lives, and it lives on, parked, after its turn has ended.
/// `agent_sessions` is that count; `agents_at_work` is how many of them
/// are starting or producing output, which the session events say and the
/// workspace list does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    pub agent_sessions: usize,
    /// Never more than `agent_sessions`.
    pub agents_at_work: usize,
    pub run_script: bool,
}

impl Activity {
    /// How many live things: agent sessions plus a running run script.
    #[must_use]
    pub const fn count(self) -> usize {
        self.agent_sessions + self.run_script as usize
    }

    /// Whether something here is working now: an agent mid-turn, or the
    /// run script. A parked agent is alive and not at work.
    #[must_use]
    pub const fn at_work(self) -> bool {
        self.agents_at_work > 0 || self.run_script
    }
}

/// The ask in a workspace that has waited longest for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    pub chat: ChatId,
    pub kind: AskKind,
}

/// The typed reading of one [`ArchcarWorkspaceSummary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFacts {
    /// Stable through a rename. Remember a workspace by this, not by `name`.
    pub id: WorkspaceId,
    pub name: String,
    /// The folder its worktree is in. Fixed for the workspace's life: a
    /// rename changes `name` and leaves this alone.
    pub path: String,
    pub repository: String,
    pub branch: String,
    pub lifecycle: Lifecycle,
    pub pull_request: Option<PullRequest>,
    pub changed_files: usize,
    pub additions: usize,
    pub deletions: usize,
    pub commits_ahead: usize,
    pub commits_behind: usize,
    /// `None` when nothing is running.
    pub activity: Option<Activity>,
    /// An agent is parked on a question for the user.
    pub awaiting_input: bool,
    /// Which chat that is and what it wants. `None` as well when an older
    /// service only says that something waits.
    pub waiting: Option<Waiting>,
    pub open_tasks: usize,
    pub blocked_tasks: usize,
    pub open_todos: usize,
    /// Set while the workspace is not ready for its first message.
    pub preparing: Option<WorkspacePreparing>,
}

impl WorkspaceFacts {
    #[must_use]
    pub fn from_summary(summary: &ArchcarWorkspaceSummary) -> Self {
        let activity = Activity {
            agent_sessions: summary.active_sessions,
            // Not in the list: see `Inventory::set_agents_at_work`.
            agents_at_work: 0,
            run_script: summary.run_running,
        };
        Self {
            id: WorkspaceId(summary.id),
            name: summary.name.clone(),
            path: summary.path.clone(),
            repository: summary.repository_name.clone(),
            branch: summary.branch.clone(),
            lifecycle: Lifecycle::parse(&summary.status),
            pull_request: summary.pull_request_number.map(|number| PullRequest {
                number,
                state: PullRequestState::parse(summary.pull_request_state.as_deref()),
                checks: CheckVerdict::parse(summary.pull_request_checks.as_deref()),
                counts: summary.pull_request_check_counts,
            }),
            changed_files: summary.changed_files,
            additions: summary.diff_additions,
            deletions: summary.diff_deletions,
            commits_ahead: summary.branch_ahead.unwrap_or(0),
            commits_behind: summary.branch_behind.unwrap_or(0),
            activity: (activity.count() > 0).then_some(activity),
            awaiting_input: summary.awaiting_input,
            waiting: summary.waiting.map(|waiting| Waiting {
                chat: ChatId(waiting.thread_id),
                kind: match waiting.kind {
                    ProviderInteractionKind::UserQuestion => AskKind::Questions,
                    ProviderInteractionKind::PlanApproval => AskKind::Plan,
                    ProviderInteractionKind::Permission => AskKind::Permission,
                },
            }),
            open_tasks: summary.open_tasks,
            blocked_tasks: summary.blocked_tasks,
            open_todos: summary.open_todos,
            preparing: summary.preparing.clone(),
        }
    }

    /// Whether something in the workspace is working now. See
    /// [`Activity::at_work`].
    #[must_use]
    pub fn at_work(&self) -> bool {
        self.activity.is_some_and(Activity::at_work)
    }

    /// Whether the branch differs from its base at all.
    #[must_use]
    pub const fn has_diff(&self) -> bool {
        self.additions > 0 || self.deletions > 0
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckVerdict, Lifecycle, PullRequestState};

    #[test]
    fn unknown_strings_fall_back_instead_of_failing() {
        assert_eq!(Lifecycle::parse("active"), Lifecycle::Active);
        assert_eq!(Lifecycle::parse("hibernating"), Lifecycle::Other);
        assert!(Lifecycle::Other.in_sidebar());
        assert!(!Lifecycle::Archived.in_sidebar());
        assert!(!Lifecycle::Deleting.in_sidebar());
        assert_eq!(
            PullRequestState::parse(Some("MERGED")),
            PullRequestState::Merged
        );
        assert_eq!(PullRequestState::parse(None), PullRequestState::Open);
        assert_eq!(CheckVerdict::parse(Some("Failure")), CheckVerdict::Failed);
        assert_eq!(CheckVerdict::parse(Some("skipped")), CheckVerdict::Unknown);
    }
}
