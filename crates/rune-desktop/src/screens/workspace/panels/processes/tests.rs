use archductor_core::archcar::protocol::ArchcarRequest;

use super::super::Panel;
use super::super::tests::{Store, WORKSPACE, asked, lock, open, refuse, snapshots};
use crate::strings::processes as copy;
use crate::ui::AsyncAction;

#[test]
fn renders_empty_and_populated_in_dark_and_light() {
    snapshots(Store::empty, Panel::Processes, "processes-empty");
    snapshots(Store::busy, Panel::Processes, "processes");
}

#[test]
fn processes_are_rows_with_statuses_not_a_block_of_text() {
    let (harness, _) = open(Store::busy(), Panel::Processes, true);
    let tree = harness.dump_tree("processes");
    let failed = tree.find("process-run-3").expect("the failed run");
    assert_eq!(failed.role, "list-item");
    assert_eq!(failed.name.as_deref(), Some(copy::row(copy::RUNS, copy::EXITED).as_str()));
    let session = tree.find("process-session-9").expect("the agent session");
    assert_eq!(
        session.name.as_deref(),
        Some(copy::row("claude --resume", copy::RUNNING).as_str())
    );
    assert!(tree.find("processes-check").is_none(), "a kind with nothing run is left out");
    let texts = harness.texts();
    assert!(texts.iter().any(|text| text.contains(&copy::exit_code(1))), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.contains("pid=") || text.contains("1766395000") || text.contains('\u{1b}')),
        "no daemon text, raw times or colour codes: {texts:?}"
    );
    assert!(texts.iter().any(|text| text.contains("ready in 412 ms")));
    assert!(harness.has_text(copy::SESSIONS));
    assert_eq!(tree.find("processes-feedback").map(|line| line.role.as_str()), Some("status"));
}

#[test]
fn run_and_stop_follow_whether_the_script_is_running() {
    let (mut harness, _) = open(Store::busy(), Panel::Processes, true);
    let disabled = |harness: &crate::testing::Harness, key: &str| {
        harness.tree().find(key).is_some_and(|button| button.has_state("disabled"))
    };
    assert!(harness.has_text("make dev"));
    assert!(!disabled(&harness, "processes-run"));
    assert!(disabled(&harness, "processes-stop"), "nothing to stop");
    harness.click("processes-run");
    assert_eq!(asked(&harness, |request| matches!(request, ArchcarRequest::RunWorkspaceScript { .. })), 1);
    assert!(harness.has_text(copy::RUN_STARTED));
    assert!(harness.has("process-run-4"), "the list was read again");
    assert!(disabled(&harness, "processes-run"), "it cannot be started twice");
    assert!(harness.has_text(copy::RUNNING_NOW));
    harness.click("processes-stop");
    assert!(harness.has_text(copy::RUN_STOPPED));
    assert!(!disabled(&harness, "processes-run"));
}

#[test]
fn a_repository_with_no_run_script_says_so_instead_of_failing() {
    let (harness, _) = open(Store::empty(), Panel::Processes, true);
    assert!(harness.has_text(copy::NO_RUN_SCRIPT));
    assert!(harness.tree().find("processes-run").is_some_and(|run| run.has_state("disabled")));
    assert!(harness.has_text(copy::EMPTY));
    assert!(harness.has_text(copy::NO_RUN_LOG));
}

#[test]
fn spotlight_turns_on_and_off_and_a_refusal_is_shown() {
    let (mut harness, store) = open(Store::busy(), Panel::Processes, true);
    assert!(harness.has_text(copy::SPOTLIGHT_OFF));
    harness.click("processes-spotlight");
    assert!(lock(&store).spotlight);
    assert!(harness.has_text(copy::SPOTLIGHT_ON));
    assert!(harness.has_text(copy::SPOTLIGHT_STARTED));
    let tree = harness.tree();
    assert_eq!(
        tree.find("processes-spotlight").and_then(|button| button.name.as_deref()),
        Some(copy::STOP_SPOTLIGHT)
    );
    harness.snapshot("processes-spotlight-on");
    refuse(&harness, |request| matches!(request, ArchcarRequest::StopSpotlight { .. }));
    harness.click("processes-spotlight");
    assert!(harness.has_text(copy::SPOTLIGHT_ON), "still on");
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).processes;
    assert!(matches!(&state.action, AsyncAction::Failed(reason) if reason.contains("the database is locked")));
}

#[test]
fn clean_up_says_what_it_did_in_plain_words() {
    let (mut harness, _) = open(Store::busy(), Panel::Processes, true);
    harness.click("processes-clean-up");
    assert!(harness.has_text(&copy::cleaned_up(3)));
    assert_eq!(copy::cleaned_up(1), "Cleaned up 1 stale record.");
}
