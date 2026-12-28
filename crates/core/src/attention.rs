//! One ranked list of what needs the human across every workspace.
//!
//! Pure derivation: a [`StatusReport`] plus background tasks in, ranked items
//! out. No database, no daemon, no I/O.

use serde::{Deserialize, Serialize};

use crate::agent_status::{AgentActivity, StatusReport, WorkspaceReport};
use crate::background_tasks::{background_task_is_terminal, BackgroundTask};
use crate::chat_transcript::TurnOutcome;

/// A terminal background task stays in the queue this long after it finished.
pub const TASK_FINISHED_WINDOW_SECONDS: u64 = 86_400;

/// A session idle this long while still working is treated as stalled.
pub const STALL_THRESHOLD_SECONDS: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttentionKind {
    AgentAsked,
    SessionFailed,
    /// A live agent mid-turn with no progress past the stall threshold.
    Stalled,
    TaskFinished,
    ChecksFailed,
    /// An open pull request, waiting on review. This detects "a PR is open",
    /// not "there are new review comments": nothing here reads comments.
    PrOpen,
    DiffReady,
    Idle,
}

impl AttentionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentAsked => "agent_asked",
            Self::SessionFailed => "session_failed",
            Self::Stalled => "stalled",
            Self::TaskFinished => "task_finished",
            Self::ChecksFailed => "checks_failed",
            Self::PrOpen => "pr_open",
            Self::DiffReady => "diff_ready",
            Self::Idle => "idle",
        }
    }

    /// Lower ranks need the human sooner.
    fn rank(self) -> u8 {
        match self {
            Self::AgentAsked => 0,
            Self::SessionFailed | Self::Stalled => 1,
            Self::TaskFinished => 2,
            Self::ChecksFailed => 3,
            Self::PrOpen => 4,
            Self::DiffReady => 5,
            Self::Idle => 6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionItem {
    pub kind: AttentionKind,
    pub workspace: String,
    pub repository: String,
    pub thread_id: Option<i64>,
    pub session_id: Option<i64>,
    pub headline: String,
    pub detail: Option<String>,
    pub rank: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionQueue {
    pub generated_at: String,
    pub items: Vec<AttentionItem>,
}

fn item(
    kind: AttentionKind,
    workspace: &WorkspaceReport,
    session: Option<(i64, Option<i64>)>,
    headline: String,
) -> AttentionItem {
    AttentionItem {
        kind,
        workspace: workspace.workspace.clone(),
        repository: workspace.repository.clone(),
        thread_id: session.and_then(|(_, thread)| thread),
        session_id: session.map(|(id, _)| id),
        headline,
        detail: None,
        rank: kind.rank(),
    }
}

/// `updated_at` is epoch seconds as a string (`workspace::timestamp()`), not
/// RFC3339. When it does not parse the task is kept: visible beats swallowed.
fn went_terminal_within_window(task: &BackgroundTask, now_ms: u64) -> bool {
    match task.updated_at.parse::<u64>() {
        Ok(updated) => (now_ms / 1000).saturating_sub(updated) <= TASK_FINISHED_WINDOW_SECONDS,
        Err(_) => true,
    }
}

fn in_archived_workspace(task: &BackgroundTask, report: &StatusReport) -> bool {
    task.workspace_name.as_deref().is_some_and(|name| {
        report.workspaces.iter().any(|w| {
            w.status == "archived" && w.workspace == name && w.repository == task.repository_name
        })
    })
}

/// Why a task's row goes nowhere, or `None` when it opens its workspace.
///
/// Both GUIs disable a row whose workspace they cannot find, so a row with no
/// explanation reads as broken. Two cases have no workspace to open: a task
/// that never got one (its `workspace_name` is unset and the repository name
/// stands in), and one whose workspace has since been deleted.
fn no_workspace_detail(task: &BackgroundTask, report: &StatusReport) -> Option<String> {
    let Some(name) = task.workspace_name.as_deref() else {
        return Some("No workspace was created for this task".to_string());
    };
    let known = report
        .workspaces
        .iter()
        .any(|w| w.workspace == name && w.repository == task.repository_name);
    (!known).then(|| format!("Workspace {name} no longer exists"))
}

/// Rank everything that wants the human. `generated_at` is carried over from
/// the report so the two timestamps agree. `now_ms` bounds how long terminal
/// background tasks linger.
pub fn derive_attention(
    report: &StatusReport,
    background_tasks: &[BackgroundTask],
    now_ms: u64,
) -> AttentionQueue {
    let mut items = Vec::new();
    for workspace in report.workspaces.iter().filter(|w| w.status != "archived") {
        let queued = workspace.sessions.iter().any(|s| s.queued_inputs > 0);
        for session in &workspace.sessions {
            let ids = Some((session.session_id, session.thread_id));
            // A pending ask only counts while the session is alive. The asks
            // of a dead session can never be answered — their native request
            // ids died with the process — and the daemon only expires them on
            // a `SessionExited` event it was running to see, so a restart can
            // leave a `pending` row behind forever. `derive_activity` already
            // requires liveness for `AwaitingInput` for the same reason.
            if session.state == AgentActivity::AwaitingInput
                || (session.alive && session.pending_interactions > 0)
            {
                items.push(item(
                    AttentionKind::AgentAsked,
                    workspace,
                    ids,
                    "Agent is waiting on you".to_string(),
                ));
            }
            if session.state == AgentActivity::Failed {
                items.push(item(
                    AttentionKind::SessionFailed,
                    workspace,
                    ids,
                    "Session failed".to_string(),
                ));
            }
            // Died with a turn still open: killed, an unexpected exit, or a
            // daemon restart mid-turn. The spec counts that with a session
            // error, so it shares the kind and the rank; only the headline
            // says which of the two happened.
            //
            // `Stopped` alone is much broader and must not raise anything. It
            // also covers a thread that was opened and never prompted
            // (`turn_outcome` is `None`), a turn the human deliberately
            // interrupted (`Interrupted`), and an old turn whose outcome was
            // never recorded (`Unknown` — "no idea", not "died mid-turn").
            // Those are not news, and `session_reports` keeps several dead
            // sessions per workspace, so each one would stack a permanent
            // rank-1 row in the most urgent tier.
            if session.state == AgentActivity::Stopped
                && session.turn_outcome == Some(TurnOutcome::Running)
            {
                items.push(item(
                    AttentionKind::SessionFailed,
                    workspace,
                    ids,
                    "Session stopped before finishing".to_string(),
                ));
            }
            if session.state == AgentActivity::Stalled {
                items.push(item(
                    AttentionKind::Stalled,
                    workspace,
                    ids,
                    "Agent looks stuck".to_string(),
                ));
            }
            if session.alive
                && session.state == AgentActivity::Finished
                && session.queued_inputs == 0
            {
                items.push(item(
                    AttentionKind::Idle,
                    workspace,
                    ids,
                    "Agent is idle".to_string(),
                ));
            }
        }
        if let Some(pr) = &workspace.pr {
            if pr
                .checks
                .as_deref()
                // `summarize_check_runs` (github_pr.rs) stores a failed rollup as
                // "failing", and `StatusReport` copies that value unchanged — this
                // must match the stored spelling, not GitHub's own "failure".
                .is_some_and(|c| c.eq_ignore_ascii_case("failing"))
            {
                items.push(item(
                    AttentionKind::ChecksFailed,
                    workspace,
                    None,
                    format!("Checks failed on PR #{}", pr.number),
                ));
            }
            if pr.state == "open" {
                items.push(item(
                    AttentionKind::PrOpen,
                    workspace,
                    None,
                    format!("PR #{} is waiting on review", pr.number),
                ));
            }
        }
        if workspace.additions + workspace.deletions > 0
            && workspace.state == Some(AgentActivity::Finished)
            && !queued
            // A merged PR already answered "ready to review" — showing it after
            // a squash merge is wrong, not merely stale. This is narrower than
            // the deferred "clear diffs on arbitrary human action": it only
            // fires once GitHub itself reports the PR merged, never on an
            // archive, a close, or any other action the human takes.
            && !workspace.pr.as_ref().is_some_and(|pr| pr.state == "merged")
        {
            items.push(item(
                AttentionKind::DiffReady,
                workspace,
                None,
                format!(
                    "+{} -{} ready to review",
                    workspace.additions, workspace.deletions
                ),
            ));
        }
    }
    for task in background_tasks
        .iter()
        .filter(|t| background_task_is_terminal(&t.status))
        .filter(|t| went_terminal_within_window(t, now_ms))
        .filter(|t| !in_archived_workspace(t, report))
    {
        items.push(AttentionItem {
            kind: AttentionKind::TaskFinished,
            workspace: task
                .workspace_name
                .clone()
                .unwrap_or_else(|| task.repository_name.clone()),
            repository: task.repository_name.clone(),
            thread_id: None,
            session_id: None,
            headline: format!("Background task {}: {}", task.status, task.title),
            detail: no_workspace_detail(task, report),
            rank: AttentionKind::TaskFinished.rank(),
        });
    }
    items.sort_by(|a, b| {
        (
            a.rank,
            &a.workspace,
            &a.repository,
            a.session_id,
            &a.headline,
        )
            .cmp(&(
                b.rank,
                &b.workspace,
                &b.repository,
                b.session_id,
                &b.headline,
            ))
    });
    AttentionQueue {
        generated_at: report.generated_at.clone(),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_status::{LivenessSource, PullRequestReport, SessionReport};
    use crate::github_pr::{summarize_check_runs, PullRequestCheckRun};

    /// 2000 s after the epoch; `task()` finished at 1000 s.
    const NOW_MS: u64 = 2_000_000;

    fn session(id: i64, state: AgentActivity) -> SessionReport {
        SessionReport {
            session_id: id,
            thread_id: Some(id * 10),
            kind: "claude".into(),
            title: None,
            alive: false,
            liveness_source: LivenessSource::Daemon,
            state,
            last_activity: None,
            idle_seconds: None,
            current_tool: None,
            turn_outcome: None,
            turns: 1,
            pending_interactions: 0,
            queued_inputs: 0,
            failure: None,
            context_percent: None,
            pr_url: None,
        }
    }

    fn workspace(name: &str, sessions: Vec<SessionReport>) -> WorkspaceReport {
        let state = sessions.iter().map(|s| s.state).max_by_key(|s| match s {
            AgentActivity::AwaitingInput => 4,
            AgentActivity::Failed | AgentActivity::Stalled => 3,
            AgentActivity::Working => 2,
            AgentActivity::Finished => 1,
            AgentActivity::Stopped => 0,
        });
        WorkspaceReport {
            workspace: name.into(),
            repository: "repo".into(),
            status: "active".into(),
            branch: format!("{name}-branch"),
            has_upstream: None,
            ahead: None,
            behind: None,
            additions: 0,
            deletions: 0,
            open_todos: 0,
            run_script: "stopped".into(),
            state,
            pr: None,
            pr_url: None,
            sessions,
        }
    }

    fn report(workspaces: Vec<WorkspaceReport>) -> StatusReport {
        StatusReport {
            schema_version: 1,
            generated_at: "2026-11-19T00:00:00Z".into(),
            workspaces,
        }
    }

    fn pr(state: &str, checks: Option<&str>) -> PullRequestReport {
        PullRequestReport {
            number: 7,
            state: state.into(),
            url: "https://example.test/pr/7".into(),
            checks: checks.map(str::to_string),
        }
    }

    fn task(status: &str) -> BackgroundTask {
        BackgroundTask {
            id: 1,
            repository_name: "repo".into(),
            workspace_name: Some("alpha".into()),
            task_id: None,
            title: "Refactor".into(),
            prompt: "do it".into(),
            provider: "claude".into(),
            status: status.into(),
            run_checks: false,
            open_pr: false,
            draft_pr: false,
            detail: String::new(),
            error: None,
            created_at: "0".into(),
            updated_at: "1000".into(),
        }
    }

    fn pairs(queue: &AttentionQueue) -> Vec<(AttentionKind, &str)> {
        queue
            .items
            .iter()
            .map(|i| (i.kind, i.workspace.as_str()))
            .collect()
    }

    #[test]
    fn awaiting_input_outranks_everything_else() {
        let mut finished = workspace("alpha", vec![session(1, AgentActivity::Finished)]);
        finished.additions = 5;
        finished.pr = Some(pr("open", Some("failure")));
        let asked = workspace("zeta", vec![session(2, AgentActivity::AwaitingInput)]);
        let failed = workspace("beta", vec![session(3, AgentActivity::Failed)]);
        let queue = derive_attention(
            &report(vec![finished, failed, asked]),
            &[task("ready")],
            NOW_MS,
        );
        assert_eq!(queue.items[0].kind, AttentionKind::AgentAsked);
        assert_eq!(queue.items[0].rank, 0);
        assert!(queue.items.iter().skip(1).all(|i| i.rank > 0));
        let ranks: Vec<u8> = queue.items.iter().map(|i| i.rank).collect();
        assert!(ranks.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn workspace_without_sessions_contributes_no_items() {
        let queue = derive_attention(&report(vec![workspace("alpha", vec![])]), &[], NOW_MS);
        assert!(queue.items.is_empty());
        assert_eq!(queue.generated_at, "2026-11-19T00:00:00Z");
    }

    #[test]
    fn archived_workspace_contributes_no_items() {
        let mut ws = workspace("alpha", vec![session(1, AgentActivity::AwaitingInput)]);
        ws.status = "archived".into();
        ws.pr = Some(pr("open", Some("failure")));
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert!(queue.items.is_empty());
    }

    #[test]
    fn finished_session_with_changes_is_diff_ready() {
        let mut ws = workspace("alpha", vec![session(1, AgentActivity::Finished)]);
        ws.additions = 3;
        ws.deletions = 1;
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::DiffReady, "alpha")]);
    }

    #[test]
    fn queued_input_suppresses_diff_ready_and_idle() {
        let mut s = session(1, AgentActivity::Finished);
        s.alive = true;
        s.queued_inputs = 1;
        let mut ws = workspace("alpha", vec![s]);
        ws.additions = 3;
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert!(queue.items.is_empty());
    }

    #[test]
    fn equal_rank_orders_by_workspace_then_session_id() {
        let b = workspace("beta", vec![session(1, AgentActivity::AwaitingInput)]);
        let a = workspace(
            "alpha",
            vec![
                session(9, AgentActivity::AwaitingInput),
                session(4, AgentActivity::AwaitingInput),
            ],
        );
        let queue = derive_attention(&report(vec![b, a]), &[], NOW_MS);
        let order: Vec<(&str, Option<i64>)> = queue
            .items
            .iter()
            .map(|i| (i.workspace.as_str(), i.session_id))
            .collect();
        assert_eq!(
            order,
            vec![("alpha", Some(4)), ("alpha", Some(9)), ("beta", Some(1))]
        );
    }

    #[test]
    fn failed_checks_on_open_pr_produce_both_items() {
        // "failing" (lowercase, as `summarize_check_runs` actually stores it),
        // matched case-insensitively — not GitHub's own "FAILURE" spelling.
        let mut ws = workspace("alpha", vec![]);
        ws.pr = Some(pr("open", Some("Failing")));
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert_eq!(
            pairs(&queue),
            vec![
                (AttentionKind::ChecksFailed, "alpha"),
                (AttentionKind::PrOpen, "alpha"),
            ]
        );
    }

    #[test]
    fn a_real_failed_check_run_produces_a_checks_failed_row() {
        // Drives `pr.checks` from the actual parser, not a hand-picked
        // literal: the P1 bug was exactly that the old fixtures repeated
        // GitHub's "failure" spelling instead of what `summarize_check_runs`
        // really stores ("failing"), so the mismatch never showed up here.
        let failing_run = PullRequestCheckRun {
            name: "ci/build".into(),
            status: "failure".into(),
            detail: None,
        };
        let summarized = summarize_check_runs(std::slice::from_ref(&failing_run));
        assert_eq!(summarized.as_deref(), Some("failing"));

        let mut ws = workspace("alpha", vec![]);
        ws.pr = Some(pr("open", summarized.as_deref()));
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert!(
            queue
                .items
                .iter()
                .any(|i| i.kind == AttentionKind::ChecksFailed),
            "a real failed check run produced no checks_failed row: {queue:?}"
        );
    }

    #[test]
    fn a_merged_pr_is_not_diff_ready() {
        // The PR already answered "ready to review"; showing the diff again
        // after a squash merge is wrong, not just stale. Narrower than the
        // deferred "clear diffs on arbitrary human action": gated on GitHub's
        // own merged state, not any other human action.
        let mut ws = workspace("alpha", vec![session(1, AgentActivity::Finished)]);
        ws.additions = 3;
        ws.pr = Some(pr("merged", None));
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert!(
            !queue
                .items
                .iter()
                .any(|i| i.kind == AttentionKind::DiffReady),
            "a merged PR's workspace still raised diff_ready: {queue:?}"
        );
    }

    #[test]
    fn an_open_pr_with_changes_is_still_diff_ready() {
        // Guards the new merged-state check from over-suppressing: an open
        // (not yet merged) PR with local changes must still surface.
        let mut ws = workspace("alpha", vec![session(1, AgentActivity::Finished)]);
        ws.additions = 3;
        ws.pr = Some(pr("open", None));
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert!(queue
            .items
            .iter()
            .any(|i| i.kind == AttentionKind::DiffReady));
    }

    #[test]
    fn an_open_pr_is_named_for_what_it_detects_not_for_comments() {
        // Nothing here reads review comments or merge blockers, so the kind
        // must not claim them: every surface labels itself from this name.
        let mut ws = workspace("alpha", vec![]);
        ws.pr = Some(pr("open", None));
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::PrOpen, "alpha")]);
        assert_eq!(AttentionKind::PrOpen.as_str(), "pr_open");
        assert_eq!(
            serde_json::to_value(AttentionKind::PrOpen).unwrap(),
            serde_json::json!("pr_open")
        );
        assert_eq!(queue.items[0].rank, 4);
    }

    #[test]
    fn terminal_background_task_produces_a_task_finished_item() {
        for status in ["ready", "failed", "cancelled"] {
            let queue = derive_attention(&report(vec![]), &[task(status)], NOW_MS);
            assert_eq!(pairs(&queue), vec![(AttentionKind::TaskFinished, "alpha")]);
            assert!(queue.items[0].headline.contains(status));
        }
    }

    #[test]
    fn active_background_task_produces_no_item() {
        let queue = derive_attention(&report(vec![]), &[task("running")], NOW_MS);
        assert!(queue.items.is_empty());
    }

    #[test]
    fn terminal_task_without_a_workspace_falls_back_to_the_repository() {
        let mut t = task("failed");
        t.workspace_name = None;
        let queue = derive_attention(&report(vec![]), &[t], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::TaskFinished, "repo")]);
        assert!(queue.items[0].detail.is_some());
    }

    #[test]
    fn terminal_task_outside_the_window_is_dropped_and_inside_is_kept() {
        let window_ms = TASK_FINISHED_WINDOW_SECONDS * 1000;
        let mut t = task("ready");
        t.updated_at = "1000".into();
        let stale = derive_attention(&report(vec![]), &[t.clone()], NOW_MS + window_ms);
        assert!(stale.items.is_empty());
        let fresh = derive_attention(&report(vec![]), &[t.clone()], NOW_MS);
        assert_eq!(pairs(&fresh), vec![(AttentionKind::TaskFinished, "alpha")]);
        t.updated_at = "not-a-number".into();
        let unparsed = derive_attention(&report(vec![]), &[t], NOW_MS + window_ms);
        assert_eq!(unparsed.items.len(), 1);
    }

    #[test]
    fn terminal_task_whose_workspace_was_deleted_says_so() {
        // The workspace is gone, so `workspace_name` names nothing the GUIs
        // can open. The row is still shown, but it has to explain itself.
        let queue = derive_attention(&report(vec![]), &[task("ready")], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::TaskFinished, "alpha")]);
        assert_eq!(
            queue.items[0].detail.as_deref(),
            Some("Workspace alpha no longer exists")
        );
        // A live workspace needs no explanation: the row opens it.
        let live = derive_attention(
            &report(vec![workspace("alpha", vec![])]),
            &[task("ready")],
            NOW_MS,
        );
        assert_eq!(live.items[0].detail, None);
    }

    #[test]
    fn terminal_task_in_an_archived_workspace_produces_no_item() {
        let mut ws = workspace("alpha", vec![]);
        ws.status = "archived".into();
        let queue = derive_attention(&report(vec![ws]), &[task("failed")], NOW_MS);
        assert!(queue.items.is_empty());
    }

    #[test]
    fn same_rank_and_workspace_orders_by_repository_then_headline() {
        let mut one = task("ready");
        one.repository_name = "zrepo".into();
        let mut two = task("ready");
        two.title = "Alpha".into();
        let mut three = task("ready");
        three.title = "Zulu".into();
        let forward = derive_attention(
            &report(vec![]),
            &[one.clone(), three.clone(), two.clone()],
            NOW_MS,
        );
        let backward = derive_attention(&report(vec![]), &[two, three, one], NOW_MS);
        assert_eq!(forward, backward);
        assert_eq!(forward.items[2].repository, "zrepo");
    }

    #[test]
    fn pending_interaction_alone_is_agent_asked() {
        let mut s = session(1, AgentActivity::Working);
        s.alive = true;
        s.pending_interactions = 1;
        let queue = derive_attention(&report(vec![workspace("alpha", vec![s])]), &[], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::AgentAsked, "alpha")]);
    }

    #[test]
    fn pending_interaction_on_a_dead_session_is_not_agent_asked() {
        // An agent parked on a permission prompt plus a daemon restart: the
        // ask is still `pending` in the store but can never be answered, and
        // the daemon that would have expired it is gone. Such a row must not
        // lead the queue forever.
        let mut s = session(1, AgentActivity::Stopped);
        s.alive = false;
        s.pending_interactions = 1;
        let queue = derive_attention(&report(vec![workspace("alpha", vec![s])]), &[], NOW_MS);
        assert!(
            !queue
                .items
                .iter()
                .any(|i| i.kind == AttentionKind::AgentAsked),
            "unanswerable ask led the queue: {queue:?}"
        );
    }

    #[test]
    fn failed_session_is_session_failed() {
        let ws = workspace("alpha", vec![session(1, AgentActivity::Failed)]);
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::SessionFailed, "alpha")]);
    }

    #[test]
    fn alive_finished_session_with_no_queue_is_idle() {
        let mut s = session(1, AgentActivity::Finished);
        s.alive = true;
        let queue = derive_attention(&report(vec![workspace("alpha", vec![s])]), &[], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::Idle, "alpha")]);
    }

    #[test]
    fn a_session_that_died_mid_turn_is_reported_as_stopped() {
        // Killed, exited unexpectedly, or interrupted by a daemon restart:
        // the turn was still open when the session went away. The spec counts
        // that with a session error, so it must not vanish.
        let mut s = session(1, AgentActivity::Stopped);
        s.turn_outcome = Some(TurnOutcome::Running);
        let ws = workspace("alpha", vec![s]);
        let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
        assert_eq!(pairs(&queue), vec![(AttentionKind::SessionFailed, "alpha")]);
        assert_eq!(queue.items[0].headline, "Session stopped before finishing");
        assert_eq!(queue.items[0].rank, 1);
        assert_eq!(queue.items[0].session_id, Some(1));
    }

    #[test]
    fn a_stopped_session_that_did_not_die_mid_turn_produces_no_item() {
        // A thread opened and never prompted, a turn the human interrupted
        // with ESC before closing the session, a turn that finished, and an
        // old turn with no recorded outcome. None of these is news, and
        // several dead sessions are kept per workspace, so each would stack a
        // permanent row in the most urgent tier.
        for outcome in [
            None,
            Some(TurnOutcome::Interrupted),
            Some(TurnOutcome::Unknown),
        ] {
            let mut s = session(1, AgentActivity::Stopped);
            s.turn_outcome = outcome;
            let ws = workspace("alpha", vec![s]);
            let queue = derive_attention(&report(vec![ws]), &[], NOW_MS);
            assert!(
                queue.items.is_empty(),
                "a stopped session with outcome {outcome:?} raised {queue:?}"
            );
        }
    }

    #[test]
    fn stalled_session_produces_a_stalled_item_ranked_with_failures() {
        // "alpha" sorts before "beta" by name, so the stalled item leads only
        // if Stalled genuinely ties SessionFailed at rank 1.
        let stalled = workspace("alpha", vec![session(1, AgentActivity::Stalled)]);
        let failed = workspace("beta", vec![session(2, AgentActivity::Failed)]);
        let queue = derive_attention(&report(vec![failed, stalled]), &[], NOW_MS);
        assert_eq!(
            pairs(&queue),
            vec![
                (AttentionKind::Stalled, "alpha"),
                (AttentionKind::SessionFailed, "beta"),
            ]
        );
        assert_eq!(queue.items[0].headline, "Agent looks stuck");
        assert_eq!(queue.items[0].rank, queue.items[1].rank);
    }
}
