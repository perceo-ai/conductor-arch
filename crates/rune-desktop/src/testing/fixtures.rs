//! Sample data: two repositories, workspaces in every state the sidebar
//! distinguishes, and two Archductors. Tests that need something else start
//! from these builders and change a field.

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRepositorySummary, ArchcarWorkspaceSummary,
};
use archductor_core::archductors::{Archductor, ArchductorTarget};
use archductor_core::github_pr::PullRequestCheckCounts;
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;

use crate::daemon::fake::FakeInventory;

/// A workspace every fixture inventory has.
pub const FIRST_WORKSPACE: &str = "payments-retry";
/// Another workspace every fixture inventory has.
pub const SECOND_WORKSPACE: &str = "sidebar-polish";
/// An Archductor every fixture inventory has.
pub const FIRST_ARCHDUCTOR: i64 = 1;

const WHEN: &str = "1766400000";

/// The inventory most tests and every headless render start with.
#[must_use]
pub fn inventory() -> FakeInventory {
    FakeInventory {
        repositories: vec![repository(1, "conductor"), repository(2, "storefront")],
        workspaces: vec![
            ArchcarWorkspaceSummary {
                active_sessions: 2,
                changed_files: 4,
                diff_additions: 128,
                diff_deletions: 17,
                ..workspace(1, FIRST_WORKSPACE, "conductor")
            },
            ArchcarWorkspaceSummary {
                active_sessions: 1,
                awaiting_input: true,
                ..workspace(2, SECOND_WORKSPACE, "conductor")
            },
            with_pull_request(
                workspace(3, "daemon-logs", "conductor"),
                311,
                "open",
                "failing",
            ),
            with_pull_request(
                workspace(4, "fix-flaky-sync", "conductor"),
                318,
                "open",
                "passing",
            ),
            with_pull_request(
                workspace(5, "old-experiment", "conductor"),
                290,
                "merged",
                "passing",
            ),
            ArchcarWorkspaceSummary {
                status: "archived".to_owned(),
                ..workspace(6, "shelved-idea", "conductor")
            },
            with_pull_request(
                workspace(7, "checkout-copy", "storefront"),
                42,
                "open",
                "pending",
            ),
            workspace(8, "payments-audit", "storefront"),
        ],
        archductors: vec![
            archductor(
                FIRST_ARCHDUCTOR,
                "Release watch",
                vec![
                    ArchductorTarget::Workspace {
                        workspace: "sidebar-polish".to_owned(),
                    },
                    ArchductorTarget::Workspace {
                        workspace: "daemon-logs".to_owned(),
                    },
                ],
            ),
            Archductor {
                watch_paused: true,
                ..archductor(2, "Night shift", Vec::new())
            },
        ],
    }
}

#[must_use]
pub fn repository(id: i64, name: &str) -> ArchcarRepositorySummary {
    ArchcarRepositorySummary {
        id,
        name: name.to_owned(),
        root_path: format!("/code/{name}"),
        default_branch: "main".to_owned(),
        remote_name: "origin".to_owned(),
        remote_url: None,
        github_repository: None,
        active_workspaces: 0,
        total_workspaces: 0,
    }
}

/// An active workspace with nothing going on: no diff, no agents, no pull
/// request.
#[must_use]
pub fn workspace(id: i64, name: &str, repository: &str) -> ArchcarWorkspaceSummary {
    ArchcarWorkspaceSummary {
        id,
        name: name.to_owned(),
        repository_name: repository.to_owned(),
        path: format!("/workspaces/{repository}/{name}"),
        branch: format!("work/{name}"),
        base_ref: "main".to_owned(),
        status: "active".to_owned(),
        open_todos: 0,
        open_tasks: 0,
        blocked_tasks: 0,
        active_sessions: 0,
        awaiting_input: false,
        waiting: None,
        run_running: false,
        preparing: None,
        changed_files: 0,
        diff_additions: 0,
        diff_deletions: 0,
        pull_request_number: None,
        pull_request_state: None,
        pull_request_checks: None,
        pull_request_check_counts: None,
        pull_request_url: None,
        branch_ahead: None,
        branch_behind: None,
        updated_at: WHEN.to_owned(),
    }
}

/// `workspace` with a pull request in `state` whose checks are `checks`.
#[must_use]
pub fn with_pull_request(
    workspace: ArchcarWorkspaceSummary,
    number: i64,
    state: &str,
    checks: &str,
) -> ArchcarWorkspaceSummary {
    let counts = match checks {
        "passing" => (12, 0, 0),
        "failing" => (10, 2, 0),
        _ => (7, 0, 5),
    };
    ArchcarWorkspaceSummary {
        pull_request_number: Some(number),
        pull_request_state: Some(state.to_owned()),
        pull_request_checks: Some(checks.to_owned()),
        pull_request_check_counts: Some(PullRequestCheckCounts {
            total: 12,
            passed: counts.0,
            failed: counts.1,
            pending: counts.2,
            skipped: 0,
            cancelled: 0,
        }),
        pull_request_url: Some(format!("https://example.invalid/pull/{number}")),
        ..workspace
    }
}

#[must_use]
pub fn archductor(id: i64, name: &str, targets: Vec<ArchductorTarget>) -> Archductor {
    Archductor {
        id,
        thread_id: id,
        name: name.to_owned(),
        provider: "claude".to_owned(),
        workspace: format!("archductor-{id}"),
        targets,
        watch_paused: false,
        running: Some(true),
        decisions: Vec::new(),
        directory: format!("/archductors/{id}"),
        created_at: WHEN.to_owned(),
        updated_at: WHEN.to_owned(),
    }
}

/// What the daemon tells a client that connects while `count` agents of
/// `workspace` are mid-turn. The workspace list only counts the sessions
/// that are alive; this is what says they are at work.
#[must_use]
pub fn agents_at_work(workspace: &str, count: i64) -> Vec<ArchcarEvent> {
    // Ids no other fixture uses.
    const FIRST: i64 = 9_000;
    (FIRST..FIRST + count)
        .map(|id| ArchcarEvent::SessionStarted {
            session_id: id,
            thread_id: id,
            workspace: workspace.to_owned(),
            kind: SessionKind::new("claude"),
            pid: 1,
            replayed: true,
            ready: false,
            runtime_state: Some(AgentSessionState::Running),
        })
        .collect()
}
