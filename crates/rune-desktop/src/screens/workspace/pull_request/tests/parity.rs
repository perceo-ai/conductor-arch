//! Parity with the Electron strip, Checks panel and review button: what
//! `docs/rune/parity/04-panels.md` §5, §6 and §7.1 list and the tests beside
//! this file do not already drive. The checklist that maps each behaviour to
//! its test is `docs/rune/checklist/wp-30b/pr-checks-terminal.md`.

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarConfiguredCheck, ArchcarEvent, ArchcarInputKind, ArchcarRequest,
    ArchcarResponse, WorkspaceGitAction,
};
use archductor_core::github_actions::WorkflowRunSummary;
use archductor_core::github_pr::PullRequestCheckCounts;
use archductor_core::session_kind::SessionKind;
use rune::{Key, Mods};

use super::super::{Asking, Msg, update};
use super::{Bench, WORKSPACE, chat, counts, run, summaries};
use crate::domain::ChatId;
use crate::domain::pull_request::tests::REPORT;
use crate::screens::workspace::{Msg as PaneMsg, update as pane_update};
use crate::settings::SplitDirection;
use crate::state::Route;
use crate::strings::pull_request as copy;
use crate::testing::{Harness, Node};
use crate::update::Msg as ShellMsg;

const PRIMARY_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

/// Another workspace of the fixture inventory, with a pull request of its
/// own.
const OTHER: &str = "daemon-logs";

fn action_button(harness: &Harness) -> Node {
    harness
        .tree()
        .find("pull-request-action")
        .cloned()
        .expect("the action button")
}

/// What assistive technology calls the element with this key.
fn name_of(harness: &Harness, key: &str) -> Option<String> {
    harness.tree().find(key).and_then(|node| node.name.clone())
}

/// Every prompt asked of the daemon so far: for which workspace, which
/// action, and for which chat.
fn prompts(bench: &Bench) -> Vec<(String, WorkspaceGitAction, Option<i64>)> {
    bench
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::GetWorkspaceGitActionPrompt {
                workspace,
                action,
                thread_id,
            } => Some((workspace, action, thread_id)),
            _ => None,
        })
        .collect()
}

/// The chats the daemon was asked to queue something in, and as what.
fn queued(bench: &Bench) -> Vec<(i64, ArchcarInputKind)> {
    bench
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::QueueChatInput {
                thread_id, kind, ..
            } => Some((thread_id, kind)),
            _ => None,
        })
        .collect()
}

fn synced(bench: &Bench) -> usize {
    bench.asked(|request| matches!(request, ArchcarRequest::RefreshPullRequest { .. }))
}

/// How often each of the Checks panel's own lists was read: the readiness
/// report, the workflow runs, the configured checks.
fn panel_reads(bench: &Bench) -> [usize; 3] {
    [
        bench.asked(|request| matches!(request, ArchcarRequest::GetPullRequestReadiness { .. })),
        bench.asked(|request| matches!(request, ArchcarRequest::ListWorkflowRuns { .. })),
        bench.asked(|request| matches!(request, ArchcarRequest::ListWorkspaceChecks { .. })),
    ]
}

fn configured() -> ArchcarConfiguredCheck {
    ArchcarConfiguredCheck {
        key: "test".to_owned(),
        label: "Unit tests".to_owned(),
        command: "make test".to_owned(),
    }
}

fn git_changed(workspace: &str) -> ArchcarEvent {
    ArchcarEvent::WorkspaceGitChanged {
        workspace: workspace.to_owned(),
    }
}

/// One branch of the Electron derivation, as the daemon would report it.
struct Branch {
    name: &'static str,
    bench: Bench,
    title: &'static str,
    /// The button's label and the prompt it asks the daemon to write.
    /// `None` when there is nothing to do.
    action: Option<(&'static str, WorkspaceGitAction)>,
}

fn branch(
    name: &'static str,
    bench: Bench,
    title: &'static str,
    action: Option<(&'static str, WorkspaceGitAction)>,
) -> Branch {
    Branch {
        name,
        bench,
        title,
        action,
    }
}

/// The fourteen branches of `workspacePrAction.ts`, in its order.
fn branches() -> Vec<Branch> {
    let open = |checks: &str, tally| Bench::new().pull_request("open", checks, tally);
    let create = Some(("Create pull request", WorkspaceGitAction::CreatePr));
    let push = Some(("Push", WorkspaceGitAction::PushBranch));
    let review = Some(("Review", WorkspaceGitAction::OpenPr));
    vec![
        branch(
            "no pull request, files changed",
            Bench::new().record(|workspace| workspace.changed_files = 3),
            "No pull request yet",
            create,
        ),
        branch(
            "no pull request, commits not pushed",
            Bench::new().saying(|said| said.summary.branch_ahead = Some(2)),
            "Unpushed commits",
            push,
        ),
        branch(
            "no pull request, the branch differs from its base",
            Bench::new().record(|workspace| workspace.diff_additions = 12),
            "No pull request yet",
            create,
        ),
        branch(
            "no pull request, nothing changed",
            Bench::new(),
            "No changes",
            None,
        ),
        branch(
            "merged",
            Bench::new()
                .pull_request("merged", "failing", counts(10, 2, 0))
                .record(|workspace| workspace.changed_files = 3),
            "Merged",
            review,
        ),
        branch(
            "closed",
            Bench::new().pull_request("closed", "passing", counts(12, 0, 0)),
            "Closed",
            review,
        ),
        branch(
            "conflict, ahead of local work",
            open("passing", counts(12, 0, 0))
                .saying(|said| said.summary.conflicting_workspaces = 2)
                .record(|workspace| workspace.changed_files = 1),
            "Conflicts with another workspace",
            Some(("Resolve conflicts", WorkspaceGitAction::OpenPr)),
        ),
        branch(
            "open, files changed",
            open("failing", counts(10, 2, 0)).record(|workspace| workspace.changed_files = 1),
            "Uncommitted changes",
            push,
        ),
        branch(
            "open, commits not pushed",
            open("failing", counts(10, 2, 0)).saying(|said| said.summary.branch_ahead = Some(2)),
            "Unpushed commits",
            push,
        ),
        branch(
            "checks failed, ahead of behind base",
            open("failing", counts(10, 2, 0)).saying(|said| said.summary.branch_behind = Some(3)),
            "Checks failing",
            Some(("Fix checks", WorkspaceGitAction::OpenPr)),
        ),
        branch(
            "checks running, ahead of behind base",
            open("pending", counts(7, 0, 5)).saying(|said| said.summary.branch_behind = Some(3)),
            "Checks running",
            review,
        ),
        branch(
            "behind base",
            open("passing", counts(12, 0, 0)).saying(|said| said.summary.branch_behind = Some(4)),
            "Behind base",
            Some(("Update branch", WorkspaceGitAction::OpenPr)),
        ),
        branch(
            "no verdict",
            open("unknown", counts(0, 0, 0)),
            "No checks reported",
            review,
        ),
        branch(
            "checks passed",
            open("passing", counts(12, 0, 0)),
            "Checks passed",
            Some(("Merge", WorkspaceGitAction::MergePr)),
        ),
    ]
}

/// The whole table, through the strip: the title the glyph carries, the
/// button's label, and the prompt a press asks the daemon to write.
#[test]
fn each_of_the_fourteen_branches_shows_its_title_and_asks_for_its_prompt() {
    let branches = branches();
    assert_eq!(branches.len(), 14);
    for Branch {
        name,
        bench,
        title,
        action,
    } in branches
    {
        let mut harness = bench.open();
        assert_eq!(
            name_of(&harness, "pull-request-glyph").as_deref(),
            Some(title),
            "{name}"
        );
        let button = action_button(&harness);
        match action {
            Some((label, prompt)) => {
                assert_eq!(button.name.as_deref(), Some(label), "{name}");
                assert!(!button.has_state("disabled"), "{name}");
                harness.click("pull-request-action");
                assert_eq!(
                    prompts(&bench),
                    [(WORKSPACE.to_owned(), prompt, Some(12))],
                    "{name}"
                );
                assert_eq!(
                    queued(&bench),
                    [(12, ArchcarInputKind::ControlCommand)],
                    "{name}"
                );
            }
            None => {
                assert!(button.has_state("disabled"), "{name}");
                harness.change(|app| update(app, Msg::Act(WORKSPACE.to_owned())));
                assert!(prompts(&bench).is_empty(), "{name}");
                assert!(queued(&bench).is_empty(), "{name}");
            }
        }
    }
}

#[test]
fn the_tally_counts_what_ran_and_shows_only_for_a_standing_about_checks() {
    let open = |checks: &str, tally| Bench::new().pull_request("open", checks, tally);
    let with_skipped = |passed: i64, skipped: i64, other: i64| PullRequestCheckCounts {
        total: passed + skipped + other,
        passed,
        failed: 0,
        pending: 0,
        skipped,
    };
    let cases = [
        (
            open("failing", counts(10, 2, 0)),
            "Checks failing",
            Some("10/12 passed, 2 failed"),
        ),
        (
            open("pending", counts(7, 0, 5)),
            "Checks running",
            Some("7/12 passed, 5 running"),
        ),
        (
            open("passing", counts(12, 0, 0)),
            "Checks passed",
            Some("12/12 passed"),
        ),
        (
            open("passing", counts(12, 0, 0)).saying(|said| said.summary.branch_behind = Some(4)),
            "Behind base",
            Some("12/12 passed"),
        ),
        // Nothing ran, so there is no "0/0 passed".
        (
            open("unknown", with_skipped(0, 2, 0)),
            "Checks skipped",
            Some("2 skipped"),
        ),
        // Skipped checks are left out of what ran.
        (
            open("unknown", with_skipped(1, 1, 1)),
            "Checks inconclusive",
            Some("1/2 passed, 1 skipped"),
        ),
        (open("unknown", counts(0, 0, 0)), "No checks reported", None),
        // A standing that is not about checks says nothing of them.
        (
            open("failing", counts(10, 2, 0)).record(|workspace| workspace.changed_files = 1),
            "Uncommitted changes",
            None,
        ),
        (
            open("failing", counts(10, 2, 0)).saying(|said| said.summary.branch_ahead = Some(1)),
            "Unpushed commits",
            None,
        ),
        (
            Bench::new().pull_request("merged", "passing", counts(12, 0, 0)),
            "Merged",
            None,
        ),
    ];
    for (bench, title, tally) in cases {
        let harness = bench.open();
        let standing = name_of(&harness, "pull-request-standing");
        match tally {
            Some(tally) => {
                assert_eq!(standing, Some(format!("{title} \u{b7} {tally}")));
                assert!(harness.has("pull-request-tally"), "{title}");
                assert!(harness.has_text(tally), "{title}");
            }
            None => {
                assert_eq!(standing.as_deref(), Some(title));
                assert!(!harness.has("pull-request-tally"), "{title}");
            }
        }
    }
}

#[test]
fn a_local_check_verdict_wins_over_github_until_its_script_has_ended() {
    let cases = [
        ("passing", "failed", "Fix checks"),
        ("failing", "passed", "Merge"),
        ("passing", "running", "Review"),
        // An exit is the script's lifecycle, not a verdict: GitHub stands.
        ("passing", "exited", "Merge"),
        ("failing", "stopped", "Fix checks"),
    ];
    for (github, local, label) in cases {
        let bench = Bench::new()
            .pull_request("open", github, counts(12, 0, 0))
            .saying(|said| said.summary.check_status = Some(local.to_owned()));
        let harness = bench.open();
        assert_eq!(
            action_button(&harness).name.as_deref(),
            Some(label),
            "{github} on GitHub, {local} here"
        );
    }
}

#[test]
fn the_number_opens_the_pull_request_in_the_browser() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    let tree = harness.tree();
    let link = tree.find("pull-request-link").expect("the number");
    assert_eq!(link.name.as_deref(), Some("#57"));
    assert_eq!(link.description.as_deref(), Some(copy::OPEN_IN_BROWSER));
    harness.click("pull-request-link");
    assert_eq!(
        harness.runtime().take_url_requests(),
        ["https://example.invalid/pull/57"]
    );
    assert!(prompts(&bench).is_empty(), "the agent is not asked");

    // A branch with no pull request has no number to press.
    let harness = Bench::new().open();
    assert!(!harness.has("pull-request-link"));
}

#[test]
fn the_open_shortcut_opens_the_pull_request_in_the_browser() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    harness.press(Key::Command('g'), PRIMARY_SHIFT);
    assert_eq!(
        harness.runtime().take_url_requests(),
        ["https://example.invalid/pull/57"]
    );

    let mut harness = Bench::new().open();
    harness.press(Key::Command('g'), PRIMARY_SHIFT);
    assert_eq!(harness.runtime().take_url_requests(), [] as [String; 0]);
}

#[test]
fn the_request_goes_to_the_chat_the_workspace_was_last_on_and_that_chat_is_shown() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    let workspace = harness
        .state()
        .inventory
        .workspace(WORKSPACE)
        .map(|facts| facts.id)
        .expect("the workspace");
    harness.change(move |app| {
        let daemon = app.daemon.identity();
        app.prefs
            .view_mut(&daemon)
            .last_chats
            .insert(workspace, ChatId(13));
    });
    harness.click("pull-request-action");
    assert_eq!(
        prompts(&bench),
        [(WORKSPACE.to_owned(), WorkspaceGitAction::MergePr, Some(13))]
    );
    assert_eq!(queued(&bench), [(13, ArchcarInputKind::ControlCommand)]);

    // With no chat remembered the first agent chat gets the request, and
    // becomes the one the workspace shows.
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    harness.click("pull-request-action");
    let state = harness.state();
    let shown = state
        .prefs
        .view(&state.daemon.identity())
        .last_chats
        .get(&workspace);
    assert_eq!(shown, Some(&ChatId(12)));
}

#[test]
fn a_closed_chat_is_never_given_the_request() {
    let closed = ArchcarChatThread {
        archived_at: Some("1766400000".to_owned()),
        ..chat(12, "claude")
    };
    let bench = Bench::new()
        .pull_request("open", "passing", counts(12, 0, 0))
        .saying(|said| said.chats = vec![chat(11, "shell"), closed, chat(13, "codex")]);
    let mut harness = bench.open();
    harness.click("pull-request-action");
    assert_eq!(queued(&bench), [(13, ArchcarInputKind::ControlCommand)]);
}

/// Where in `requests` the first one `wanted` accepts is.
fn step(requests: &[ArchcarRequest], wanted: fn(&ArchcarRequest) -> bool) -> usize {
    requests
        .iter()
        .position(wanted)
        .expect("every step was taken")
}

#[test]
fn the_steps_run_in_order_for_the_chat_s_own_agent() {
    let bench = Bench::new().pull_request("open", "failing", counts(10, 2, 0));
    let mut harness = bench.open();
    let before = bench.daemon.requests().len();
    harness.click("pull-request-action");
    let after: Vec<ArchcarRequest> = bench.daemon.requests().into_iter().skip(before).collect();
    let list = step(&after, |request| {
        matches!(request, ArchcarRequest::ListChatThreads { .. })
    });
    let prompt = step(&after, |request| {
        matches!(request, ArchcarRequest::GetWorkspaceGitActionPrompt { .. })
    });
    let session = step(&after, |request| {
        matches!(request, ArchcarRequest::EnsureChatThreadSession { .. })
    });
    let queue = step(&after, |request| {
        matches!(request, ArchcarRequest::QueueChatInput { .. })
    });
    assert!(
        list < prompt && prompt < session && session < queue,
        "{after:?}"
    );

    let session = after.iter().find_map(|request| match request {
        ArchcarRequest::EnsureChatThreadSession {
            workspace,
            thread_id,
            kind,
            ..
        } => Some((workspace.as_str(), *thread_id, *kind)),
        _ => None,
    });
    assert_eq!(session, Some((WORKSPACE, 12, SessionKind::CLAUDE)));
    let queue = after.iter().find_map(|request| match request {
        ArchcarRequest::QueueChatInput {
            visible_input,
            session_kind,
            ..
        } => Some((visible_input.as_deref(), *session_kind)),
        _ => None,
    });
    // What the chat shows is the daemon's short line, not the whole prompt.
    assert_eq!(queue, Some((Some("Shown in chat"), SessionKind::CLAUDE)));
}

#[test]
fn a_chat_made_for_a_request_starts_on_the_fallback_agent() {
    let bench = Bench::new()
        .pull_request("open", "passing", counts(12, 0, 0))
        .saying(|said| said.chats = vec![chat(11, "shell")]);
    let mut harness = bench.open();
    harness.click("pull-request-action");
    let made: Vec<(String, String, String)> = bench
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::CreateChatThread {
                workspace,
                provider,
                title,
            } if title == copy::GIT_CHAT => Some((workspace, provider, title)),
            _ => None,
        })
        .collect();
    assert_eq!(
        made,
        [(
            WORKSPACE.to_owned(),
            "codex".to_owned(),
            copy::GIT_CHAT.to_owned()
        )]
    );
    // The new chat's own agent is the one started to read the request.
    assert_eq!(
        bench.asked(|request| matches!(
            request,
            ArchcarRequest::EnsureChatThreadSession { thread_id: 99, kind, .. }
                if *kind == SessionKind::CODEX
        )),
        1
    );
    assert_eq!(
        prompts(&bench),
        [(WORKSPACE.to_owned(), WorkspaceGitAction::MergePr, Some(99))]
    );
}

#[test]
fn a_second_request_is_not_made_while_one_is_on_its_way() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    harness.change(|app| {
        app.screens.workspace.pull_request.ensure(WORKSPACE).asking = Some(Asking::Review);
    });
    let review = harness
        .tree()
        .find("review-button")
        .cloned()
        .expect("the review button");
    assert_eq!(review.name.as_deref(), Some(copy::ASKING));
    assert!(review.has_state("disabled"));
    assert!(action_button(&harness).has_state("disabled"));

    harness.change(|app| update(app, Msg::Act(WORKSPACE.to_owned())));
    harness.change(|app| update(app, Msg::Review(WORKSPACE.to_owned())));
    assert!(prompts(&bench).is_empty());
    assert!(queued(&bench).is_empty());
}

#[test]
fn a_review_with_no_chat_to_go_to_makes_one_named_for_it() {
    let bench = Bench::new().saying(|said| said.chats = Vec::new());
    let mut harness = bench.open();
    harness.click("review-button");
    let made = bench.asked(|request| {
        matches!(
            request,
            ArchcarRequest::CreateChatThread { workspace, title, .. }
                if workspace == WORKSPACE && title == copy::REVIEW_CHAT
        )
    });
    assert_eq!(made, 1);
    // A review is the "look at the pull request" prompt, queued as a review.
    assert_eq!(
        prompts(&bench),
        [(WORKSPACE.to_owned(), WorkspaceGitAction::OpenPr, Some(99))]
    );
    assert_eq!(queued(&bench), [(99, ArchcarInputKind::ReviewPrompt)]);
}

#[test]
fn a_review_that_cannot_be_asked_for_says_so_and_frees_the_button() {
    let bench = Bench::new();
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::GetWorkspaceGitActionPrompt { .. }).then(|| {
            ArchcarResponse::Error {
                message: "the prompt could not be written".to_owned(),
            }
        })
    });
    let mut harness = bench.open();
    harness.click("review-button");
    assert!(harness.has_text(copy::NOT_ASKED));
    assert!(queued(&bench).is_empty());
    let entry = harness
        .state()
        .screens
        .workspace
        .pull_request
        .entry(WORKSPACE);
    assert_eq!(entry.and_then(|entry| entry.asking), None);
    assert_eq!(
        name_of(&harness, "review-button").as_deref(),
        Some(copy::REVIEW)
    );
}

#[test]
fn the_review_shortcut_asks_for_the_pane_with_focus_only() {
    let bench = Bench::new();
    let mut harness = bench.open();
    harness.change(|app| {
        let msg = PaneMsg::OpenInSplit {
            name: OTHER.to_owned(),
            direction: SplitDirection::Right,
        };
        pane_update(app, msg);
    });
    let mut reviewed: Vec<String> = Vec::new();
    for pane in [0, 1] {
        harness.change(move |app| pane_update(app, PaneMsg::FocusPane(pane)));
        let focused = harness
            .state()
            .nav
            .workspace()
            .map(str::to_owned)
            .expect("a pane has focus");
        reviewed.push(focused);
        harness.press(Key::Command('r'), PRIMARY_SHIFT);
        let asked: Vec<String> = prompts(&bench)
            .into_iter()
            .map(|(workspace, ..)| workspace)
            .collect();
        assert_eq!(asked, reviewed);
    }
    assert!(reviewed.contains(&WORKSPACE.to_owned()), "{reviewed:?}");
    assert!(reviewed.contains(&OTHER.to_owned()), "{reviewed:?}");
    assert_eq!(
        queued(&bench)
            .into_iter()
            .filter(|(_, kind)| *kind == ArchcarInputKind::ReviewPrompt)
            .count(),
        2
    );
}

#[test]
fn nothing_is_read_on_the_timer_while_the_window_is_in_the_background() {
    let bench = Bench::new().saying(|said| said.summary.check_status = Some("running".to_owned()));
    let mut harness = bench.open();
    harness.set_window_focused(false);
    let before = summaries(&bench);
    harness.advance(120.0);
    assert_eq!(summaries(&bench), before, "nobody is looking");
    harness.set_window_focused(true);
    assert!(
        summaries(&bench) > before,
        "coming back reads what was missed"
    );
}

#[test]
fn a_reconnect_and_an_inventory_change_read_the_summary_again() {
    let bench = Bench::new();
    let mut harness = bench.open();
    let before = summaries(&bench);
    harness.dispatch(ShellMsg::Resync);
    let resynced = summaries(&bench);
    assert!(resynced > before, "events were missed: read again");

    bench.say(|said| said.summary.branch_ahead = Some(2));
    harness.emit(ArchcarEvent::InventoryChanged {
        scope: "workspace".to_owned(),
        workspace: Some(WORKSPACE.to_owned()),
        repository: None,
    });
    assert!(summaries(&bench) > resynced);
    assert_eq!(action_button(&harness).name.as_deref(), Some("Push"));
}

#[test]
fn github_is_asked_about_a_branch_with_work_and_no_pull_request_window_focused_or_not() {
    let bench = Bench::new().record(|workspace| workspace.diff_additions = 12);
    let mut harness = bench.open();
    harness.advance(1.0);
    assert_eq!(
        synced(&bench),
        1,
        "a pull request opened elsewhere is only found by asking"
    );
    let requests = bench.daemon.requests();
    let sync = requests
        .iter()
        .position(|request| matches!(request, ArchcarRequest::RefreshPullRequest { .. }))
        .expect("the sync");
    assert!(
        requests
            .iter()
            .skip(sync)
            .any(|request| matches!(request, ArchcarRequest::GetChecksSummary { .. })),
        "the summary is read again once GitHub has answered"
    );

    // The summary's timer waits for the window; this one does not.
    harness.set_window_focused(false);
    harness.advance(61.0);
    assert_eq!(synced(&bench), 2);

    // Nothing to open a pull request for, or one that is closed: never.
    for idle in [
        Bench::new(),
        Bench::new().pull_request("closed", "passing", counts(12, 0, 0)),
    ] {
        let mut harness = idle.open();
        harness.advance(120.0);
        assert_eq!(synced(&idle), 0);
    }
}

#[test]
fn a_sync_that_fails_says_nothing_and_is_tried_again_a_minute_later() {
    let bench = Bench::new().pull_request("open", "pending", counts(7, 0, 5));
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::RefreshPullRequest { .. }).then(|| {
            ArchcarResponse::Error {
                message: "gh is not signed in".to_owned(),
            }
        })
    });
    let mut harness = bench.open();
    harness.advance(1.0);
    assert_eq!(synced(&bench), 1);
    assert!(
        !harness
            .texts()
            .iter()
            .any(|text| text.contains("gh is not signed in")),
        "{:?}",
        harness.texts()
    );
    harness.advance(30.0);
    assert_eq!(synced(&bench), 1, "one at a time, a minute apart");
    harness.advance(31.0);
    assert_eq!(synced(&bench), 2);
}

#[test]
fn the_last_summary_stays_through_a_failed_read_and_a_visit_to_another_workspace() {
    let bench = Bench::new().saying(|said| said.summary.branch_ahead = Some(2));
    let mut harness = bench.open();
    assert_eq!(action_button(&harness).name.as_deref(), Some("Push"));

    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::GetChecksSummary { .. }).then(|| ArchcarResponse::Error {
            message: "the daemon is busy".to_owned(),
        })
    });
    let before = summaries(&bench);
    harness.emit(git_changed(WORKSPACE));
    assert_eq!(summaries(&bench), before + 1);
    assert_eq!(
        action_button(&harness).name.as_deref(),
        Some("Push"),
        "stale checks beat no checks"
    );

    // Another workspace never borrows this one's summary.
    harness.dispatch(ShellMsg::Navigate(Route::Workspace { name: OTHER.into() }));
    let state = &harness.state().screens.workspace.pull_request;
    assert!(
        state
            .entry(OTHER)
            .is_none_or(|entry| entry.summary.is_none())
    );
    assert!(
        state
            .entry(WORKSPACE)
            .is_some_and(|entry| entry.summary.is_some())
    );

    harness.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: WORKSPACE.into(),
    }));
    assert_eq!(action_button(&harness).name.as_deref(), Some("Push"));
}

#[test]
fn the_review_line_says_what_github_decided() {
    let cases = [
        ("APPROVED", "Approved"),
        ("CHANGES_REQUESTED", "Changes requested"),
        ("REVIEW_REQUIRED", "Review required"),
        ("UNKNOWN", copy::checks::WAITING_FOR_REVIEW),
        ("DISMISSED_BY_BOT", "Dismissed by bot"),
    ];
    for (decision, words) in cases {
        let bench = Bench::new()
            .pull_request("open", "passing", counts(12, 0, 0))
            .saying(|said| {
                said.report = format!("Review decision: {decision}\n\nChecks:\n- none\n");
            });
        let harness = bench.open();
        assert!(harness.has("checks-review-decision"), "{decision}");
        assert!(harness.has_text(words), "{decision}: {:?}", harness.texts());
    }

    // A pull request GitHub has said nothing about yet is waiting too.
    let harness = Bench::new()
        .pull_request("open", "passing", counts(12, 0, 0))
        .open();
    assert!(harness.has_text(copy::checks::WAITING_FOR_REVIEW));

    // No pull request: the strip says "Unpushed commits" here, so these
    // words can only be the review line's.
    let harness = Bench::new()
        .saying(|said| {
            said.summary.branch_ahead = Some(2);
            said.configured = vec![configured()];
        })
        .open();
    assert!(harness.has("checks-review-decision"));
    assert!(harness.has_text(copy::checks::NO_PULL_REQUEST));
}

/// Electron's Checks panel had its own "Open pull request" link beside the
/// review status.
#[test]
fn the_checks_panel_links_to_the_pull_request() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let harness = bench.open();
    let tree = harness.tree();
    let panel = tree.find("checks-panel").expect("the Checks panel");
    let opens_the_pull_request = |node: &Node| {
        [node.name.as_deref(), node.description.as_deref()]
            .into_iter()
            .flatten()
            .any(|words| words.contains("Open") && words.contains("pull request"))
    };
    assert!(
        panel
            .walk()
            .any(|node| node.can("click") && opens_the_pull_request(node)),
        "{:?}",
        panel.names()
    );
}

#[test]
fn the_first_eight_workflow_runs_are_listed_with_how_each_went() {
    let runs = vec![
        run("CI", 140, "completed", "failure"),
        run("Docs", 139, "completed", "success"),
        run("Nightly", 138, "completed", "cancelled"),
        run("Lint", 137, "queued", ""),
        run("Deploy", 136, "in_progress", ""),
        run("Audit", 135, "completed", "timed_out"),
        run("Bench", 134, "completed", "skipped"),
        run("Release", 133, "completed", "action_required"),
        run("Ninth", 132, "completed", "success"),
        run("Tenth", 131, "completed", "success"),
    ];
    let bench = Bench::new()
        .pull_request("open", "failing", counts(10, 2, 0))
        .saying(|said| said.runs = runs);
    let mut harness = bench.open();
    let tree = harness.tree();
    let rows: Vec<&str> = (0..8)
        .map(|index| {
            tree.find(&format!("run-{index}"))
                .and_then(|row| row.name.as_deref())
                .expect("a row for each of the first eight")
        })
        .collect();
    assert_eq!(
        rows,
        [
            "CI, failed",
            "Docs, passed",
            "Nightly, cancelled",
            "Lint, running",
            "Deploy, running",
            "Audit, failed",
            "Bench, skipped",
            "Release, failed",
        ]
    );
    assert!(tree.find("run-8").is_none(), "the ninth is left out");
    assert!(harness.has_text("#140"));

    let open = tree.find("run-0-open").expect("the run's link");
    assert_eq!(
        open.name.as_deref(),
        Some(copy::checks::open_run("CI").as_str())
    );
    harness.click("run-0-open");
    assert_eq!(
        harness.runtime().take_url_requests(),
        ["https://example.invalid/runs/140"]
    );
}

#[test]
fn the_runs_section_says_when_it_has_nothing_to_list() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    assert!(harness.has_text(copy::checks::NO_RUNS));

    harness.change(|app| {
        let runs = &mut app
            .screens
            .workspace
            .pull_request
            .ensure(WORKSPACE)
            .panel
            .runs;
        runs.value = None;
        runs.loading = true;
    });
    assert!(harness.has_text(copy::checks::LOADING_RUNS));

    bench.daemon.respond(|request| match request {
        ArchcarRequest::ListWorkflowRuns { workspace } => Some(ArchcarResponse::WorkflowRuns {
            workspace: workspace.clone(),
            summary: WorkflowRunSummary {
                unavailable: Some("gh is not installed".to_owned()),
                ..WorkflowRunSummary::default()
            },
        }),
        _ => None,
    });
    harness.click("checks-reload");
    assert!(harness.has_text(copy::checks::RUNS_UNAVAILABLE));
    assert!(!harness.has_text(copy::checks::NO_RUNS));
    assert!(!harness.has_text(copy::checks::LOADING_RUNS));
}

#[test]
fn the_pull_request_s_checks_are_listed_and_open_in_the_browser() {
    let bench = Bench::new()
        .pull_request("open", "failing", counts(10, 2, 0))
        .saying(|said| {
            said.report = REPORT.to_owned();
            said.configured = vec![configured()];
        });
    let mut harness = bench.open();
    let tree = harness.tree();
    let rows: Vec<&str> = (0..5)
        .map(|index| {
            tree.find(&format!("check-{index}"))
                .and_then(|row| row.name.as_deref())
                .expect("a row for each check in the report")
        })
        .collect();
    assert_eq!(
        rows,
        [
            "build, passed",
            "lint, failed",
            "CI: deploy - preview, running",
            "docs, skipped",
            "e2e, no result",
        ]
    );
    // GitHub's checks take the place of the repository's own.
    assert!(tree.find("configured-test").is_none());

    let open = tree.find("check-1-open").expect("the check's link");
    assert_eq!(
        open.name.as_deref(),
        Some(copy::checks::open_check("lint").as_str())
    );
    // A detail that is not a web address is not offered as a link.
    assert!(tree.find("check-3-open").is_none());
    harness.click("check-1-open");
    assert_eq!(
        harness.runtime().take_url_requests(),
        ["https://example.invalid/runs/2"]
    );
}

#[test]
fn the_repository_s_own_checks_stand_in_until_github_reports_some() {
    let bench = Bench::new().saying(|said| said.configured = vec![configured()]);
    let harness = bench.open();
    let tree = harness.tree();
    let row = tree.find("configured-test").expect("the configured check");
    // It cannot be run from here, so it has no result to show.
    assert_eq!(row.name.as_deref(), Some("Unit tests, not run from here"));
    assert!(tree.find("configured-test-open").is_none());

    // The same holds for a pull request GitHub lists no checks for.
    let bench = Bench::new()
        .pull_request("open", "unknown", counts(0, 0, 0))
        .saying(|said| said.configured = vec![configured()]);
    assert!(bench.open().has("configured-test"));
}

#[test]
fn a_branch_with_nothing_to_check_says_so() {
    let harness = Bench::new().open();
    assert!(harness.has("checks-empty"));
    assert!(harness.has_text(copy::checks::EMPTY));

    // A pull request with no checks keeps its sections and says there are
    // none.
    let harness = Bench::new()
        .pull_request("open", "unknown", counts(0, 0, 0))
        .open();
    assert!(!harness.has("checks-empty"));
    assert!(harness.has_text(copy::checks::NO_CHECKS));
}

#[test]
fn the_checks_panel_reads_its_lists_once_and_only_the_summary_follows_git() {
    let bench = Bench::new().pull_request("open", "pending", counts(7, 0, 5));
    let mut harness = bench.open();
    assert_eq!(panel_reads(&bench), [1, 1, 1]);
    let before = summaries(&bench);
    harness.emit(git_changed(WORKSPACE));
    harness.advance(300.0);
    assert_eq!(
        panel_reads(&bench),
        [1, 1, 1],
        "no event and no timer reads the lists again"
    );
    assert!(summaries(&bench) > before);

    harness.click("checks-reload");
    assert_eq!(panel_reads(&bench), [2, 2, 2]);

    // No pull request: GitHub has no report to ask for.
    let bench = Bench::new();
    let harness = bench.open();
    assert!(harness.has("checks-panel"));
    assert_eq!(panel_reads(&bench), [0, 1, 1]);
}
