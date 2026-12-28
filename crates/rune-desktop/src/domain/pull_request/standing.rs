//! Where a workspace's pull request stands and the one action that follows.
//!
//! The standing is the sidebar's git state plus the one thing the sidebar
//! cannot see, a conflict with another workspace. It is derived by the same
//! function the sidebar uses, over facts brought up to date with the checks
//! summary, so the strip and the sidebar row cannot disagree.

use archductor_core::archcar::protocol::WorkspaceGitAction;
use archductor_core::github_pr::PullRequestCheckCounts;

use super::ChecksSummary;
use crate::domain::workspace::{PullRequestState, WorkspaceFacts};
use crate::domain::{GitState, GitStateKind, Tone};

/// Where the branch and its pull request stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standing {
    /// An open pull request whose files another workspace is also changing.
    Conflict,
    Git(GitStateKind),
}

/// What the strip's button does. Every one of these asks the agent, in the
/// workspace's chat; none runs git from the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    CreatePullRequest,
    Push,
    ResolveConflicts,
    FixChecks,
    UpdateBranch,
    /// Deal with the open comments of a review.
    AnswerReview,
    Review,
    Merge,
}

impl Action {
    pub const ALL: [Self; 8] = [
        Self::CreatePullRequest,
        Self::Push,
        Self::ResolveConflicts,
        Self::FixChecks,
        Self::UpdateBranch,
        Self::AnswerReview,
        Self::Review,
        Self::Merge,
    ];

    /// The prompt the daemon writes for this action. Five of the eight are
    /// the same prompt: the agent reads the pull request's state and works
    /// out what it needs.
    #[must_use]
    pub const fn prompt(self) -> WorkspaceGitAction {
        match self {
            Self::CreatePullRequest => WorkspaceGitAction::CreatePr,
            Self::Push => WorkspaceGitAction::PushBranch,
            Self::Merge => WorkspaceGitAction::MergePr,
            Self::ResolveConflicts
            | Self::FixChecks
            | Self::UpdateBranch
            | Self::AnswerReview
            | Self::Review => WorkspaceGitAction::OpenPr,
        }
    }
}

impl Standing {
    /// The action table. `None` means there is nothing to do.
    #[must_use]
    pub const fn action(self) -> Option<Action> {
        match self {
            Self::Conflict => Some(Action::ResolveConflicts),
            Self::Git(kind) => match kind {
                // Nothing for the agent to do. After a merge, what follows is a
                // new branch, and the service makes that.
                GitStateKind::NoChanges | GitStateKind::Merged => None,
                GitStateKind::NoPullRequest => Some(Action::CreatePullRequest),
                GitStateKind::Uncommitted | GitStateKind::Unpushed => Some(Action::Push),
                GitStateKind::ChecksFailed => Some(Action::FixChecks),
                GitStateKind::BehindBase => Some(Action::UpdateBranch),
                GitStateKind::ChecksRunning
                | GitStateKind::ChecksUnknown
                | GitStateKind::Closed => Some(Action::Review),
                GitStateKind::Ready => Some(Action::Merge),
            },
        }
    }

    /// Whether the pull request is merged, so the workspace can go on with
    /// something new.
    #[must_use]
    pub const fn is_merged(self) -> bool {
        matches!(self, Self::Git(GitStateKind::Merged))
    }

    #[must_use]
    pub const fn tone(self) -> Tone {
        match self {
            Self::Conflict => Tone::Failed,
            Self::Git(kind) => kind.tone(),
        }
    }

    /// Whether the glyph may move: work in flight, or something blocking.
    #[must_use]
    pub const fn wants_attention(self) -> bool {
        matches!(
            self,
            Self::Conflict | Self::Git(GitStateKind::ChecksFailed | GitStateKind::ChecksRunning)
        )
    }
}

/// Everything the strip shows for one workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strip {
    pub standing: Standing,
    pub pull_request: Option<i64>,
    /// Present when the standing is about checks and GitHub reported some.
    pub counts: Option<PullRequestCheckCounts>,
}

impl Strip {
    /// `pushed_ahead` is the workspace record's own count of unpushed
    /// commits, `None` when the branch has no upstream. `checks` is the last
    /// summary read, which wins over the record wherever both speak.
    #[must_use]
    pub fn of(
        facts: &WorkspaceFacts,
        pushed_ahead: Option<usize>,
        checks: Option<&ChecksSummary>,
    ) -> Self {
        let seen = up_to_date(facts, pushed_ahead, checks);
        let open = seen
            .pull_request
            .is_some_and(|pr| pr.state == PullRequestState::Open);
        let conflicts = checks.map_or(0, |checks| checks.conflicting_workspaces);
        let git = GitState::of(&seen);
        if open && conflicts > 0 {
            return Self {
                standing: Standing::Conflict,
                pull_request: git.pull_request,
                // "Merge conflicts · 3/3 passed" would bury what needs doing.
                counts: None,
            };
        }
        Self {
            standing: Standing::Git(git.kind),
            pull_request: git.pull_request,
            counts: git.counts,
        }
    }

    #[must_use]
    pub const fn action(&self) -> Option<Action> {
        self.standing.action()
    }
}

/// The workspace's facts with the checks summary laid over them.
fn up_to_date(
    facts: &WorkspaceFacts,
    pushed_ahead: Option<usize>,
    checks: Option<&ChecksSummary>,
) -> WorkspaceFacts {
    let mut seen = facts.clone();
    seen.commits_ahead = checks
        .and_then(|checks| checks.commits_ahead)
        .or(pushed_ahead)
        .or_else(|| checks.map(|checks| checks.commits_ahead_of_base))
        .unwrap_or(0);
    let Some(checks) = checks else {
        return seen;
    };
    seen.commits_behind = checks.commits_behind.unwrap_or(facts.commits_behind);
    if let Some(pr) = &mut seen.pull_request {
        pr.checks = checks.local.or(checks.rollup).unwrap_or(pr.checks);
        pr.counts = checks.counts.or(pr.counts);
    }
    seen
}
