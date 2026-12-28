//! Where a workspace stands: the one classifier behind the Dashboard's
//! columns, its cards and History.
//!
//! The Electron app had three (`bucketOf` in the Dashboard, `stateOf` in
//! History, `workspaceStatusKind` for the colours) with three vocabularies
//! that disagreed: a workspace could sit in "Review" under a "Running"
//! stripe, and History had no way to say an agent was waiting. This is the
//! only one here. The CLI should use it too; see `docs/rune/CLEANUP.md`.

use super::workspace::{Lifecycle, PullRequestState, WorkspaceFacts};

/// What a workspace is waiting on. First match wins, in the order of
/// [`Stage::of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Nothing moves until a person acts: an agent asked a question, or a
    /// task is blocked.
    NeedsYou,
    /// An agent session or the run script is live.
    Running,
    /// A pull request is open.
    Review,
    /// Nothing in flight: start something, or pick it back up.
    Ready,
    Archived,
}

impl Stage {
    /// The Dashboard's columns, left to right.
    pub const BOARD: [Self; 5] = [
        Self::NeedsYou,
        Self::Ready,
        Self::Running,
        Self::Review,
        Self::Archived,
    ];

    /// The stage of a workspace, or `None` for one that is being deleted:
    /// it is on its way out and belongs on no list.
    ///
    /// Waiting on a person outranks everything live, because it is the only
    /// state that stops making progress until someone acts. An open pull
    /// request outranks a running agent: the workspace is in review, and the
    /// card's badges still say an agent is at work.
    #[must_use]
    pub fn of(facts: &WorkspaceFacts) -> Option<Self> {
        match facts.lifecycle {
            Lifecycle::Deleting => return None,
            Lifecycle::Archived => return Some(Self::Archived),
            Lifecycle::Active | Lifecycle::Other => {}
        }
        let in_review = facts
            .pull_request
            .is_some_and(|pull_request| pull_request.state == PullRequestState::Open);
        Some(if facts.awaiting_input || facts.blocked_tasks > 0 {
            Self::NeedsYou
        } else if in_review {
            Self::Review
        } else if facts.at_work() {
            Self::Running
        } else {
            Self::Ready
        })
    }

    /// How soon a person should look, most urgent first. History sorts by
    /// this.
    #[must_use]
    pub const fn urgency(self) -> u8 {
        match self {
            Self::NeedsYou => 0,
            Self::Running => 1,
            Self::Review => 2,
            Self::Ready => 3,
            Self::Archived => 4,
        }
    }

    #[must_use]
    pub const fn is_archived(self) -> bool {
        matches!(self, Self::Archived)
    }
}

#[cfg(test)]
mod tests {
    use super::Stage;
    use crate::domain::workspace::{
        Activity, CheckVerdict, Lifecycle, PullRequest, PullRequestState, WorkspaceFacts,
    };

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

    fn pull_request(state: PullRequestState) -> PullRequest {
        PullRequest {
            number: 7,
            state,
            checks: CheckVerdict::Passed,
            counts: None,
        }
    }

    const AGENT: Option<Activity> = Some(Activity {
        agent_sessions: 1,
        agents_at_work: 1,
        run_script: false,
    });
    const PARKED_AGENT: Option<Activity> = Some(Activity {
        agent_sessions: 1,
        agents_at_work: 0,
        run_script: false,
    });
    const RUN_SCRIPT: Option<Activity> = Some(Activity {
        agent_sessions: 0,
        agents_at_work: 0,
        run_script: true,
    });

    /// One table for every surface: the Dashboard column, the card's mark
    /// and the History state all come from the stage in the last column.
    #[test]
    fn every_workspace_state_maps_to_one_stage() {
        let open = Some(pull_request(PullRequestState::Open));
        let table: Vec<(&str, WorkspaceFacts, Option<Stage>)> = vec![
            ("nothing going on", facts(), Some(Stage::Ready)),
            (
                "uncommitted changes only",
                WorkspaceFacts {
                    changed_files: 3,
                    additions: 9,
                    ..facts()
                },
                Some(Stage::Ready),
            ),
            (
                "an agent at work",
                WorkspaceFacts {
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::Running),
            ),
            (
                "an agent alive and parked after its turn",
                WorkspaceFacts {
                    activity: PARKED_AGENT,
                    ..facts()
                },
                Some(Stage::Ready),
            ),
            (
                "the run script alone",
                WorkspaceFacts {
                    activity: RUN_SCRIPT,
                    ..facts()
                },
                Some(Stage::Running),
            ),
            (
                "an open pull request",
                WorkspaceFacts {
                    pull_request: open,
                    ..facts()
                },
                Some(Stage::Review),
            ),
            (
                "an open pull request with an agent at work",
                WorkspaceFacts {
                    pull_request: open,
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::Review),
            ),
            (
                "a merged pull request is no longer in review",
                WorkspaceFacts {
                    pull_request: Some(pull_request(PullRequestState::Merged)),
                    ..facts()
                },
                Some(Stage::Ready),
            ),
            (
                "a closed pull request with an agent at work",
                WorkspaceFacts {
                    pull_request: Some(pull_request(PullRequestState::Closed)),
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::Running),
            ),
            (
                "an agent waiting for an answer",
                WorkspaceFacts {
                    awaiting_input: true,
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::NeedsYou),
            ),
            (
                "waiting outranks an open pull request",
                WorkspaceFacts {
                    awaiting_input: true,
                    pull_request: open,
                    ..facts()
                },
                Some(Stage::NeedsYou),
            ),
            (
                "a blocked task",
                WorkspaceFacts {
                    blocked_tasks: 1,
                    open_tasks: 2,
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::NeedsYou),
            ),
            (
                "open tasks that are not blocked",
                WorkspaceFacts {
                    open_tasks: 2,
                    ..facts()
                },
                Some(Stage::Ready),
            ),
            (
                "archived outranks everything",
                WorkspaceFacts {
                    lifecycle: Lifecycle::Archived,
                    awaiting_input: true,
                    pull_request: open,
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::Archived),
            ),
            (
                "a status this build does not know reads as active",
                WorkspaceFacts {
                    lifecycle: Lifecycle::Other,
                    activity: AGENT,
                    ..facts()
                },
                Some(Stage::Running),
            ),
            (
                "being deleted",
                WorkspaceFacts {
                    lifecycle: Lifecycle::Deleting,
                    awaiting_input: true,
                    ..facts()
                },
                None,
            ),
        ];
        for (case, facts, stage) in table {
            assert_eq!(Stage::of(&facts), stage, "{case}");
        }
    }

    #[test]
    fn the_board_shows_every_stage_once_and_history_orders_them_all() {
        let mut board = Stage::BOARD;
        board.sort_by_key(|stage| stage.urgency());
        assert_eq!(
            board,
            [
                Stage::NeedsYou,
                Stage::Running,
                Stage::Review,
                Stage::Ready,
                Stage::Archived
            ]
        );
        assert!(Stage::Archived.is_archived());
        assert!(!Stage::Ready.is_archived());
    }
}
