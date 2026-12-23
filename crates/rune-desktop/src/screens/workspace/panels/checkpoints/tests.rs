use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Mods};

use super::super::Panel;
use super::super::tests::{Store, WORKSPACE, asked, field_name, lock, open, pick, refuse, snapshots};
use crate::strings::panels as shared;
use crate::strings::checkpoints as copy;
use crate::ui::AsyncAction;

fn restores(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RestoreCheckpoint { .. })
}

fn deletes(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::DeleteCheckpoint { .. })
}

fn prompt_text(harness: &crate::testing::Harness) -> String {
    let tree = harness.tree();
    let dialog = tree
        .walk()
        .find(|node| node.role == "alert-dialog")
        .expect("a confirmation");
    dialog.names().join(" ")
}

#[test]
fn renders_empty_and_populated_in_dark_and_light() {
    snapshots(Store::empty, Panel::Checkpoints, "checkpoints-empty");
    snapshots(Store::busy, Panel::Checkpoints, "checkpoints");
}

#[test]
fn rows_show_a_time_people_read_and_name_their_buttons() {
    let (harness, _) = open(Store::busy(), Panel::Checkpoints, true);
    let tree = harness.dump_tree("checkpoints");
    let row = tree.find("checkpoint-2").expect("the newest checkpoint");
    assert_eq!(row.role, "list-item");
    assert_eq!(row.name.as_deref(), Some("Before the retry rewrite"));
    let restore = tree.find("checkpoint-2-restore").expect("restore");
    assert_eq!(restore.name.as_deref(), Some(copy::RESTORE));
    assert_eq!(restore.description.as_deref(), Some("Before the retry rewrite"));
    let delete = tree.find("checkpoint-2-delete").expect("delete");
    assert_eq!(
        delete.name.as_deref(),
        Some(copy::action(copy::DELETE, "Before the retry rewrite").as_str())
    );
    assert_eq!(
        field_name(&tree, "checkpoint-draft"),
        Some(copy::NEW)
    );
    assert_eq!(
        tree.find("checkpoints-feedback").map(|line| line.role.as_str()),
        Some("status")
    );
    let texts = harness.texts();
    assert!(!texts.iter().any(|text| text.contains("1766400000") || text.contains("#2")), "{texts:?}");
}

#[test]
fn creating_a_checkpoint_lists_it_and_says_so() {
    let (mut harness, store) = open(Store::empty(), Panel::Checkpoints, true);
    let tree = harness.tree();
    assert!(tree.find("checkpoint-create").is_some_and(|create| create.has_state("disabled")));
    harness.type_into("checkpoint-draft", "Before the refactor");
    harness.press(Key::Enter, Mods::default());
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::CreateCheckpoint { workspace, message }
            if workspace == WORKSPACE && message == "Before the refactor"
    )));
    assert_eq!(lock(&store).checkpoints.len(), 1);
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).checkpoints;
    assert_eq!(state.action, AsyncAction::Done(copy::created("Before the refactor")));
    assert_eq!(state.draft.text, "");
    assert!(harness.has_text("Before the refactor"));
    assert!(harness.has_text(&copy::created("Before the refactor")));
}

#[test]
fn restore_asks_first_and_names_what_will_be_lost() {
    let (mut harness, _) = open(Store::busy(), Panel::Checkpoints, true);
    harness.daemon.update_inventory(|inventory| {
        if let Some(workspace) = inventory.workspaces.iter_mut().find(|have| have.name == WORKSPACE) {
            workspace.changed_files = 4;
        }
    });
    harness.dispatch(crate::update::Msg::Refresh);
    harness.click("checkpoint-1-restore");
    assert_eq!(asked(&harness, restores), 0, "nothing is restored before the answer");
    let said = prompt_text(&harness);
    assert!(said.contains(copy::RESTORE_TITLE), "{said}");
    assert!(said.contains("Tests green"), "names the checkpoint: {said}");
    assert!(said.contains("not committed will be discarded"), "{said}");
    assert!(said.contains("will be deleted"), "untracked files: {said}");
    assert!(said.contains("4 changed files"), "{said}");
    assert_eq!(harness.focused().as_deref(), Some("prompt-cancel"), "Return alone discards nothing");
    harness.snapshot("checkpoints-restore-confirm");
    harness.assert_accessible();

    harness.press(Key::Escape, Mods::default());
    assert_eq!(asked(&harness, restores), 0);

    harness.click("checkpoint-1-restore");
    harness.click("prompt-confirm");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::RestoreCheckpoint { workspace, checkpoint_id: 1 } if workspace == WORKSPACE
    )));
    assert!(harness.has_text(&copy::restored("Tests green")));
}

#[test]
fn delete_asks_first_and_a_refusal_is_shown() {
    let (mut harness, store) = open(Store::busy(), Panel::Checkpoints, true);
    harness.click("checkpoint-2-delete");
    assert_eq!(asked(&harness, deletes), 0);
    assert!(prompt_text(&harness).contains("Before the retry rewrite"));
    harness.click("prompt-confirm");
    assert_eq!(asked(&harness, deletes), 1);
    assert_eq!(lock(&store).checkpoints.len(), 1);
    assert!(!harness.has("checkpoint-2"));
    assert!(harness.has_text(&copy::deleted("Before the retry rewrite")));

    refuse(&harness, deletes);
    harness.click("checkpoint-1-delete");
    harness.click("prompt-confirm");
    assert!(harness.has("checkpoint-1"), "still listed");
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).checkpoints;
    assert!(matches!(&state.action, AsyncAction::Failed(reason) if reason.contains("the database is locked")));
}

#[test]
fn compare_opens_one_comparison_and_tells_added_from_removed_without_colour() {
    let (mut harness, store) = open(Store::busy(), Panel::Checkpoints, true);
    harness.click("checkpoint-2-compare");
    assert!(harness.has("checkpoint-2-comparison"));
    let tree = harness.tree();
    let compare = tree.find("checkpoint-2-compare").expect("the button");
    assert_eq!(compare.name.as_deref(), Some(copy::HIDE_COMPARISON));
    let descriptions: Vec<&str> = tree.walk().filter_map(|node| node.description.as_deref()).collect();
    assert!(descriptions.contains(&copy::ADDED_LINE), "{descriptions:?}");
    assert!(descriptions.contains(&copy::REMOVED_LINE));
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (mut harness, _) = open(Store::busy(), Panel::Checkpoints, dark);
        harness.click("checkpoint-2-compare");
        harness.snapshot(&format!("checkpoints-compare-{mode}"));
        harness.assert_accessible();
    }

    // Another checkpoint's comparison replaces it; pressing again closes.
    harness.click("checkpoint-1-compare");
    assert!(!harness.has("checkpoint-2-comparison"));
    assert!(harness.has("checkpoint-1-comparison"));
    harness.click("checkpoint-1-compare");
    assert!(!harness.has("checkpoint-1-comparison"));

    // No differences, and a comparison cut short, each say so in words.
    lock(&store).diff = String::new();
    harness.click("checkpoint-1-compare");
    assert!(harness.has_text(copy::NO_DIFFERENCES));
    harness.click("checkpoint-1-compare");
    {
        let mut store = lock(&store);
        store.diff = super::super::tests::DIFF.to_owned();
        store.truncated = true;
    }
    harness.click("checkpoint-1-compare");
    assert!(harness.has_text(copy::CUT_SHORT));
}

#[test]
fn a_list_that_cannot_be_read_says_why_and_offers_another_try() {
    // Opened on another panel, so this is the checkpoints' first read.
    let (mut harness, _) = open(Store::busy(), Panel::Timeline, true);
    refuse(&harness, |request| matches!(request, ArchcarRequest::ListCheckpoints { .. }));
    pick(&mut harness, Panel::Checkpoints);
    assert!(harness.has("checkpoints-failed"));
    assert!(!harness.has("checkpoints-empty"), "a failure is never shown as an empty list");
    assert!(harness.has_text(shared::NOT_READ));
    assert!(harness.texts().iter().any(|text| text.contains("the database is locked")));
    let tree = harness.tree();
    assert_eq!(
        tree.find("checkpoints-failed-retry").and_then(|retry| retry.name.as_deref()),
        Some(shared::TRY_AGAIN)
    );
    let reads = |request: &ArchcarRequest| matches!(request, ArchcarRequest::ListCheckpoints { .. });
    let before = asked(&harness, reads);
    harness.click("checkpoints-failed-retry");
    assert_eq!(asked(&harness, reads), before + 1);
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (mut harness, _) = open(Store::busy(), Panel::Timeline, dark);
        refuse(&harness, reads);
        pick(&mut harness, Panel::Checkpoints);
        harness.snapshot(&format!("checkpoints-failed-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn a_comparison_closed_and_reopened_keeps_the_answer_read_on_reopening() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use archductor_core::archcar::protocol::ArchcarResponse;

    let (mut harness, _) = open(Store::busy(), Panel::Checkpoints, true);
    // Whichever comparison is answered first sees the workspace as it is
    // now; one answered after it carries what it was before.
    let answered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&answered);
    harness.daemon.respond(move |request| match request {
        ArchcarRequest::CompareCheckpoint {
            workspace,
            checkpoint_id,
        } => {
            let diff = if count.fetch_add(1, Ordering::SeqCst) == 0 { "fresh" } else { "stale" };
            Some(ArchcarResponse::CheckpointDiff {
                workspace: workspace.clone(),
                checkpoint_id: *checkpoint_id,
                diff: diff.to_owned(),
                truncated: false,
            })
        }
        _ => None,
    });
    let daemon = harness.state().daemon.clone();
    daemon.park();
    // Opened, closed before it answers, and opened again.
    for _ in 0..3 {
        harness.click("checkpoint-1-compare");
    }
    // Newest first: the reopened comparison is answered before the first.
    while daemon.release_newest() {
        harness.settle();
    }
    assert_eq!(answered.load(Ordering::SeqCst), 2, "one read per opening");
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).checkpoints;
    let open = state.comparison.as_ref().expect("the comparison is open");
    assert_eq!(open.checkpoint, 1);
    let diff = open.diff.value().expect("the comparison has its diff");
    assert_eq!(diff.text, "fresh", "the answer read on reopening stays");
}
