use archductor_core::archcar::protocol::{ArchcarChecksSummary, WorkspaceGitAction};
use archductor_core::github_actions::WorkflowRun;
use archductor_core::github_pr::PullRequestCheckCounts;

use super::{
    Action, ChecksSummary, Outcome, Readiness, ReviewDecision, Standing, Strip, run_outcome,
    summary_due, worth_syncing,
};
use crate::domain::workspace::{
    CheckVerdict, Lifecycle, PullRequest, PullRequestState, WorkspaceFacts,
};
use crate::domain::{GitStateKind, WorkspaceId};

fn facts() -> WorkspaceFacts {
    WorkspaceFacts {
        id: WorkspaceId(1),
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

fn pull_request(state: PullRequestState, checks: CheckVerdict) -> PullRequest {
    PullRequest {
        number: 7,
        state,
        checks,
        counts: None,
    }
}

/// A checks summary with nothing going on. Shared with the screen's tests.
pub(crate) fn wire() -> ArchcarChecksSummary {
    ArchcarChecksSummary {
        workspace: "helix".into(),
        changed_files: 0,
        run_status: None,
        check_status: None,
        check_exit_code: None,
        session_status: None,
        active_sessions: 0,
        open_todos: 0,
        total_todos: 0,
        open_review_comments: 0,
        source_branch_ahead: 0,
        branch_ahead: None,
        branch_behind: None,
        pull_request_number: None,
        pull_request_state: None,
        pull_request_checks: None,
        pull_request_check_counts: None,
        conflicting_workspaces: 0,
    }
}

fn checks(edit: impl FnOnce(&mut ArchcarChecksSummary)) -> ChecksSummary {
    let mut summary = wire();
    edit(&mut summary);
    ChecksSummary::from_wire(&summary)
}

/// One row of the action table: what the workspace record says, what the
/// checks summary says, and what the strip must show for it.
struct Case {
    name: &'static str,
    pull_request: Option<PullRequest>,
    changed_files: usize,
    additions: usize,
    pushed_ahead: Option<usize>,
    checks: Option<ChecksSummary>,
    standing: Standing,
    action: Option<Action>,
}

impl Case {
    fn new(name: &'static str, standing: Standing, action: Option<Action>) -> Self {
        Self {
            name,
            pull_request: None,
            changed_files: 0,
            additions: 0,
            pushed_ahead: None,
            checks: None,
            standing,
            action,
        }
    }

    fn open(mut self, verdict: CheckVerdict) -> Self {
        self.pull_request = Some(pull_request(PullRequestState::Open, verdict));
        self
    }
}

fn git(kind: GitStateKind) -> Standing {
    Standing::Git(kind)
}

/// The fourteen branches of the Electron derivation, in its order.
#[test]
fn the_action_table() {
    let cases = [
        Case {
            changed_files: 2,
            ..Case::new(
                "no pull request, uncommitted files",
                git(GitStateKind::NoPullRequest),
                Some(Action::CreatePullRequest),
            )
        },
        Case {
            pushed_ahead: Some(1),
            ..Case::new(
                "no pull request, unpushed commits",
                git(GitStateKind::Unpushed),
                Some(Action::Push),
            )
        },
        Case {
            additions: 12,
            ..Case::new(
                "no pull request, pushed work",
                git(GitStateKind::NoPullRequest),
                Some(Action::CreatePullRequest),
            )
        },
        Case::new("nothing at all", git(GitStateKind::NoChanges), None),
        Case {
            pull_request: Some(pull_request(PullRequestState::Merged, CheckVerdict::Failed)),
            changed_files: 3,
            ..Case::new("merged", git(GitStateKind::Merged), None)
        },
        Case {
            pull_request: Some(pull_request(PullRequestState::Closed, CheckVerdict::Passed)),
            ..Case::new("closed", git(GitStateKind::Closed), Some(Action::Review))
        },
        Case {
            changed_files: 1,
            checks: Some(checks(|summary| summary.conflicting_workspaces = 2)),
            ..Case::new(
                "conflict outranks local work",
                Standing::Conflict,
                Some(Action::ResolveConflicts),
            )
            .open(CheckVerdict::Passed)
        },
        Case {
            changed_files: 1,
            ..Case::new(
                "open, uncommitted files",
                git(GitStateKind::Uncommitted),
                Some(Action::Push),
            )
            .open(CheckVerdict::Failed)
        },
        Case {
            pushed_ahead: Some(2),
            ..Case::new(
                "open, unpushed commits",
                git(GitStateKind::Unpushed),
                Some(Action::Push),
            )
            .open(CheckVerdict::Failed)
        },
        Case {
            checks: Some(checks(|summary| summary.branch_behind = Some(3))),
            ..Case::new(
                "failing checks outrank behind base",
                git(GitStateKind::ChecksFailed),
                Some(Action::FixChecks),
            )
            .open(CheckVerdict::Failed)
        },
        Case::new(
            "checks running",
            git(GitStateKind::ChecksRunning),
            Some(Action::Review),
        )
        .open(CheckVerdict::Running),
        Case {
            checks: Some(checks(|summary| summary.branch_behind = Some(3))),
            ..Case::new(
                "behind base",
                git(GitStateKind::BehindBase),
                Some(Action::UpdateBranch),
            )
            .open(CheckVerdict::Passed)
        },
        Case::new(
            "no checks reported",
            git(GitStateKind::ChecksUnknown),
            Some(Action::Review),
        )
        .open(CheckVerdict::Unknown),
        Case::new("ready", git(GitStateKind::Ready), Some(Action::Merge))
            .open(CheckVerdict::Passed),
    ];
    for case in cases {
        let facts = WorkspaceFacts {
            pull_request: case.pull_request,
            changed_files: case.changed_files,
            additions: case.additions,
            ..facts()
        };
        let strip = Strip::of(&facts, case.pushed_ahead, case.checks.as_ref());
        assert_eq!(strip.standing, case.standing, "{}", case.name);
        assert_eq!(strip.action(), case.action, "{}", case.name);
    }
}

#[test]
fn every_action_has_a_prompt_and_five_share_one() {
    let review = [
        Action::ResolveConflicts,
        Action::FixChecks,
        Action::UpdateBranch,
        Action::AnswerReview,
        Action::Review,
    ];
    for action in Action::ALL {
        let expected = match action {
            Action::CreatePullRequest => WorkspaceGitAction::CreatePr,
            Action::Push => WorkspaceGitAction::PushBranch,
            Action::Merge => WorkspaceGitAction::MergePr,
            _ => WorkspaceGitAction::OpenPr,
        };
        assert_eq!(action.prompt(), expected);
        assert_eq!(
            review.contains(&action),
            expected == WorkspaceGitAction::OpenPr
        );
    }
}

#[test]
fn the_summary_wins_over_the_workspace_record() {
    // The record still says failing; the summary has the newer rollup.
    let facts = WorkspaceFacts {
        pull_request: Some(pull_request(PullRequestState::Open, CheckVerdict::Failed)),
        ..facts()
    };
    let counts = PullRequestCheckCounts {
        total: 3,
        passed: 3,
        failed: 0,
        pending: 0,
        skipped: 0,
        cancelled: 0,
    };
    let newer = checks(|summary| {
        summary.pull_request_checks = Some("passing".into());
        summary.pull_request_check_counts = Some(counts);
    });
    let strip = Strip::of(&facts, None, Some(&newer));
    assert_eq!(strip.standing, git(GitStateKind::Ready));
    assert_eq!(strip.counts, Some(counts));
    assert_eq!(strip.pull_request, Some(7));
}

#[test]
fn a_running_local_check_is_a_verdict_and_a_finished_one_is_not() {
    let facts = WorkspaceFacts {
        pull_request: Some(pull_request(PullRequestState::Open, CheckVerdict::Passed)),
        ..facts()
    };
    let running = checks(|summary| summary.check_status = Some("running".into()));
    assert!(running.busy);
    assert_eq!(
        Strip::of(&facts, None, Some(&running)).standing,
        git(GitStateKind::ChecksRunning)
    );
    // An exit, even a clean one, says nothing about the pull request.
    for finished in ["exited", "stopped"] {
        let done = checks(|summary| summary.check_status = Some(finished.into()));
        assert_eq!(done.local, None);
        assert!(!done.busy);
        assert_eq!(
            Strip::of(&facts, None, Some(&done)).standing,
            git(GitStateKind::Ready)
        );
    }
    let run_script = checks(|summary| summary.run_status = Some("running".into()));
    assert!(run_script.busy);
    assert_eq!(run_script.local, None);
}

#[test]
fn unpushed_commits_fall_back_to_commits_ahead_of_the_base() {
    let no_upstream = checks(|summary| summary.source_branch_ahead = 4);
    assert_eq!(
        Strip::of(&facts(), None, Some(&no_upstream)).standing,
        git(GitStateKind::Unpushed)
    );
    // A known count of zero is an answer; the fallback does not replace it.
    assert_eq!(
        Strip::of(&facts(), Some(0), Some(&no_upstream)).standing,
        git(GitStateKind::NoChanges)
    );
}

#[test]
fn a_conflict_hides_the_tally_and_only_counts_on_an_open_pull_request() {
    let conflicting = checks(|summary| {
        summary.conflicting_workspaces = 1;
        summary.pull_request_check_counts = Some(PullRequestCheckCounts {
            total: 2,
            passed: 2,
            failed: 0,
            pending: 0,
            skipped: 0,
            cancelled: 0,
        });
    });
    let open = WorkspaceFacts {
        pull_request: Some(pull_request(PullRequestState::Open, CheckVerdict::Passed)),
        ..facts()
    };
    let strip = Strip::of(&open, None, Some(&conflicting));
    assert_eq!(strip.standing, Standing::Conflict);
    assert_eq!(strip.counts, None);
    assert!(strip.standing.wants_attention());
    let none = Strip::of(&facts(), None, Some(&conflicting));
    assert_eq!(none.standing, git(GitStateKind::NoChanges));
}

#[test]
fn syncing_is_for_open_pull_requests_and_branches_with_work() {
    assert!(!worth_syncing(&facts()));
    let worked = WorkspaceFacts {
        deletions: 1,
        ..facts()
    };
    assert!(worth_syncing(&worked));
    for (state, expected) in [
        (PullRequestState::Open, true),
        (PullRequestState::Merged, false),
        (PullRequestState::Closed, false),
    ] {
        let facts = WorkspaceFacts {
            pull_request: Some(pull_request(state, CheckVerdict::Unknown)),
            ..facts()
        };
        assert_eq!(worth_syncing(&facts), expected, "{state:?}");
    }
}

#[test]
fn the_summary_is_read_sooner_while_something_runs_and_never_in_the_background() {
    assert_eq!(summary_due(100.0, true, true), Some(110.0));
    assert_eq!(summary_due(100.0, false, true), Some(160.0));
    assert_eq!(summary_due(100.0, true, false), None);
}

pub(crate) const REPORT: &str = "\
PR readiness for workspace helix.
State: OPEN
Merge state: BLOCKED
Review decision: CHANGES_REQUESTED

Rollup:
- Reviews: 1 latest, 0 top-level comments
- Checks: 1 passing, 1 failing, 1 pending, 0 other

Attention needed:
- Review decision: CHANGES_REQUESTED
- Failing check: lint: failure - https://example.invalid/runs/2

Checks:
- build: pass - https://example.invalid/runs/1
- lint: failure - https://example.invalid/runs/2
- CI: deploy - preview: in_progress
- docs: skipped - Not needed: no docs changed
- e2e

Deployments:
- preview: success - https://preview.example.invalid
";

#[test]
fn the_readiness_report_is_read_into_typed_checks() {
    let readiness = Readiness::parse(REPORT);
    assert_eq!(readiness.review, ReviewDecision::ChangesRequested);
    let rows: Vec<(&str, Outcome, Option<&str>)> = readiness
        .checks
        .iter()
        .map(|check| (check.name.as_str(), check.outcome, check.link.as_deref()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "build",
                Outcome::Passed,
                Some("https://example.invalid/runs/1")
            ),
            (
                "lint",
                Outcome::Failed,
                Some("https://example.invalid/runs/2")
            ),
            // A name may hold both separators.
            ("CI: deploy - preview", Outcome::Running, None),
            // A detail that is not a web address is never a link.
            ("docs", Outcome::Skipped, None),
            // A line with no status keeps its name and is not guessed at.
            ("e2e", Outcome::Unknown, None),
        ]
    );
    // The deployments section is not the checks section.
    assert!(readiness.checks.iter().all(|check| check.name != "preview"));
}

#[test]
fn a_report_without_checks_or_a_decision_reads_as_empty() {
    let readiness = Readiness::parse("Review decision: UNKNOWN\n\nChecks:\n- none\n");
    assert_eq!(readiness.review, ReviewDecision::Undecided);
    assert_eq!(readiness.checks, []);
    assert_eq!(Readiness::parse("").review, ReviewDecision::Undecided);
    assert_eq!(
        Readiness::parse("Review decision: DISMISSED_BY_BOT").review,
        ReviewDecision::Other("dismissed by bot".into())
    );
    assert_eq!(
        Readiness::parse("Review decision: approved").review,
        ReviewDecision::Approved
    );
}

fn run(status: &str, conclusion: &str) -> WorkflowRun {
    WorkflowRun {
        name: "CI".into(),
        status: status.into(),
        conclusion: conclusion.into(),
        branch: "helix".into(),
        url: "https://example.invalid/runs/9".into(),
        started_at: String::new(),
        number: 9,
    }
}

#[test]
fn workflow_runs_read_as_one_outcome_each() {
    for (status, conclusion, expected) in [
        ("completed", "success", Outcome::Passed),
        ("completed", "failure", Outcome::Failed),
        ("completed", "timed_out", Outcome::Failed),
        ("completed", "action_required", Outcome::Failed),
        ("queued", "", Outcome::Running),
        ("in_progress", "", Outcome::Running),
        ("pending", "", Outcome::Running),
        ("completed", "cancelled", Outcome::Cancelled),
        ("completed", "skipped", Outcome::Skipped),
        ("completed", "stale", Outcome::Unknown),
    ] {
        assert_eq!(
            run_outcome(&run(status, conclusion)),
            expected,
            "{status} {conclusion}"
        );
    }
}
