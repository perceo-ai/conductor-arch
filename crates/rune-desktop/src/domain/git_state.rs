//! The one glyph at the start of a workspace row: where its branch stands.
//!
//! Eleven states, first match wins. Ported from the Electron app's
//! `workspacePrAction.ts`, minus the per-workspace checks summary the sidebar
//! never has (that belongs to the pull request bar).

use archductor_core::github_pr::PullRequestCheckCounts;

use super::workspace::{CheckVerdict, PullRequest, PullRequestState, WorkspaceFacts};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GitStateKind {
    NoChanges,
    NoPullRequest,
    Uncommitted,
    Unpushed,
    ChecksRunning,
    ChecksFailed,
    ChecksUnknown,
    BehindBase,
    Ready,
    Merged,
    Closed,
}

/// How loudly a state reads. Maps to a theme colour in the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    Muted,
    Pending,
    Failed,
    Ready,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitState {
    pub kind: GitStateKind,
    pub pull_request: Option<i64>,
    /// Present when the state is about checks and GitHub reported some.
    pub counts: Option<PullRequestCheckCounts>,
}

impl GitStateKind {
    #[must_use]
    pub const fn tone(self) -> Tone {
        match self {
            Self::NoChanges | Self::NoPullRequest | Self::ChecksUnknown | Self::Closed => {
                Tone::Muted
            }
            Self::Uncommitted | Self::Unpushed | Self::ChecksRunning | Self::BehindBase => {
                Tone::Pending
            }
            Self::ChecksFailed => Tone::Failed,
            Self::Ready => Tone::Ready,
            Self::Merged => Tone::Merged,
        }
    }

    const fn is_about_checks(self) -> bool {
        matches!(
            self,
            Self::ChecksFailed
                | Self::ChecksRunning
                | Self::ChecksUnknown
                | Self::BehindBase
                | Self::Ready
        )
    }
}

impl GitStateKind {
    /// Where `pull_request` stands on GitHub, whatever its workspace holds.
    #[must_use]
    pub const fn of_pull_request(pull_request: &PullRequest) -> Self {
        match (pull_request.state, pull_request.checks) {
            (PullRequestState::Merged, _) => Self::Merged,
            (PullRequestState::Closed, _) => Self::Closed,
            (PullRequestState::Open, CheckVerdict::Failed) => Self::ChecksFailed,
            (PullRequestState::Open, CheckVerdict::Running) => Self::ChecksRunning,
            (PullRequestState::Open, CheckVerdict::Unknown) => Self::ChecksUnknown,
            (PullRequestState::Open, CheckVerdict::Passed) => Self::Ready,
        }
    }
}

impl GitState {
    #[must_use]
    pub fn of(facts: &WorkspaceFacts) -> Self {
        let kind = kind_of(facts);
        let pull_request = facts.pull_request;
        Self {
            kind,
            pull_request: pull_request.map(|pr| pr.number),
            counts: pull_request
                .and_then(|pr| pr.counts)
                .filter(|counts| kind.is_about_checks() && counts.total > 0),
        }
    }
}

fn kind_of(facts: &WorkspaceFacts) -> GitStateKind {
    let Some(pr) = facts.pull_request else {
        return if facts.changed_files > 0 {
            GitStateKind::NoPullRequest
        } else if facts.commits_ahead > 0 {
            GitStateKind::Unpushed
        } else if facts.has_diff() {
            GitStateKind::NoPullRequest
        } else {
            GitStateKind::NoChanges
        };
    };
    match pr.state {
        PullRequestState::Merged => return GitStateKind::Merged,
        PullRequestState::Closed => return GitStateKind::Closed,
        PullRequestState::Open => {}
    }
    if facts.changed_files > 0 {
        return GitStateKind::Uncommitted;
    }
    if facts.commits_ahead > 0 {
        return GitStateKind::Unpushed;
    }
    match pr.checks {
        CheckVerdict::Failed => GitStateKind::ChecksFailed,
        CheckVerdict::Running => GitStateKind::ChecksRunning,
        _ if facts.commits_behind > 0 => GitStateKind::BehindBase,
        CheckVerdict::Unknown => GitStateKind::ChecksUnknown,
        CheckVerdict::Passed => GitStateKind::Ready,
    }
}

#[cfg(test)]
mod tests {
    use super::{GitState, GitStateKind, Tone};
    use crate::domain::workspace::{
        CheckVerdict, Lifecycle, PullRequest, PullRequestState, WorkspaceFacts,
    };
    use archductor_core::github_pr::PullRequestCheckCounts;

    fn facts() -> WorkspaceFacts {
        WorkspaceFacts {
            id: crate::domain::WorkspaceId(1),
            name: "helix".into(),
            path: "/workspaces/repo/helix".into(),
            repository: "repo".into(),
            branch: "helix".into(),
            lifecycle: Lifecycle::Active,
            pull_request: None,
            changed_files: 0,
            additions: 0,
            deletions: 0,
            commits_ahead: 0,
            commits_behind: 0,
            activity: None,
            awaiting_input: false,
            waiting: None,
            open_tasks: 0,
            blocked_tasks: 0,
            open_todos: 0,
            preparing: None,
        }
    }

    fn open_pr(checks: CheckVerdict) -> PullRequest {
        PullRequest {
            number: 7,
            state: PullRequestState::Open,
            checks,
            counts: Some(PullRequestCheckCounts {
                total: 3,
                passed: 2,
                failed: 1,
                pending: 0,
                skipped: 0,
                cancelled: 0,
            }),
        }
    }

    #[test]
    fn without_a_pull_request_the_state_follows_local_work() {
        assert_eq!(GitState::of(&facts()).kind, GitStateKind::NoChanges);
        let dirty = WorkspaceFacts {
            changed_files: 2,
            ..facts()
        };
        assert_eq!(GitState::of(&dirty).kind, GitStateKind::NoPullRequest);
        let ahead = WorkspaceFacts {
            commits_ahead: 1,
            ..facts()
        };
        assert_eq!(GitState::of(&ahead).kind, GitStateKind::Unpushed);
        let committed = WorkspaceFacts {
            additions: 4,
            ..facts()
        };
        assert_eq!(GitState::of(&committed).kind, GitStateKind::NoPullRequest);
    }

    #[test]
    fn local_work_outranks_checks_and_failure_outranks_behind() {
        let dirty = WorkspaceFacts {
            pull_request: Some(open_pr(CheckVerdict::Failed)),
            changed_files: 1,
            ..facts()
        };
        assert_eq!(GitState::of(&dirty).kind, GitStateKind::Uncommitted);
        let failing = WorkspaceFacts {
            pull_request: Some(open_pr(CheckVerdict::Failed)),
            commits_behind: 3,
            ..facts()
        };
        let state = GitState::of(&failing);
        assert_eq!(state.kind, GitStateKind::ChecksFailed);
        assert_eq!(state.kind.tone(), Tone::Failed);
        assert_eq!(state.counts.map(|c| c.failed), Some(1));
        let behind = WorkspaceFacts {
            pull_request: Some(open_pr(CheckVerdict::Passed)),
            commits_behind: 3,
            ..facts()
        };
        assert_eq!(GitState::of(&behind).kind, GitStateKind::BehindBase);
    }

    #[test]
    fn a_merged_pull_request_ends_the_story_and_drops_the_counts() {
        let merged = WorkspaceFacts {
            pull_request: Some(PullRequest {
                state: PullRequestState::Merged,
                ..open_pr(CheckVerdict::Failed)
            }),
            changed_files: 9,
            ..facts()
        };
        let state = GitState::of(&merged);
        assert_eq!(state.kind, GitStateKind::Merged);
        assert_eq!(state.counts, None);
        assert_eq!(state.pull_request, Some(7));
    }

    #[test]
    fn passing_checks_on_a_current_branch_are_ready() {
        let ready = WorkspaceFacts {
            pull_request: Some(open_pr(CheckVerdict::Passed)),
            ..facts()
        };
        assert_eq!(GitState::of(&ready).kind, GitStateKind::Ready);
    }
}
