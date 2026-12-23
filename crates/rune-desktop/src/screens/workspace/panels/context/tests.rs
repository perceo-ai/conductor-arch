use archductor_core::archcar::protocol::ArchcarRequest;

use super::super::Panel;
use super::super::tests::{Store, WORKSPACE, asked, field_name, lock, open, snapshots};
use crate::domain::context::ContextKind;
use crate::strings::context as copy;

fn removes(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RemoveContextAttachment { .. })
}

#[test]
fn renders_empty_and_populated_in_dark_and_light() {
    snapshots(Store::empty, Panel::Context, "context-empty");
    snapshots(Store::busy, Panel::Context, "context");
}

#[test]
fn lists_what_was_added_here_with_a_labelled_form() {
    let (harness, _) = open(Store::busy(), Panel::Context, true);
    let tree = harness.dump_tree("context");
    assert!(tree.find("context-1").is_some());
    assert!(tree.find("context-2").is_some());
    assert!(tree.find("context-3").is_none(), "another source's entries are not shown yet");
    assert!(harness.has_text(copy::PINNED));
    assert!(!harness.texts().iter().any(|text| text.contains('📌')));
    assert_eq!(
        field_name(&tree, "context-draft"),
        Some(copy::NEW)
    );
    assert_eq!(
        tree.find("context-kind-trigger").and_then(|select| select.name.as_deref()),
        Some(copy::KIND)
    );
    assert_eq!(
        tree.find("context-1-remove").and_then(|remove| remove.name.as_deref()),
        Some(copy::remove("Payments must never retry a declined card.").as_str())
    );
    assert_eq!(tree.find("context-feedback").map(|line| line.role.as_str()), Some("status"));
}

#[test]
fn adds_a_note_pinned_or_not_as_the_chosen_kind() {
    let (mut harness, store) = open(Store::empty(), Panel::Context, true);
    harness.type_into("context-draft", "Use the staging key");
    harness.click("context-add-pinned");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::AddContextAttachment { workspace, source, kind, body_or_ref, pinned: true, .. }
            if workspace == WORKSPACE && source == "local" && kind == "note" && body_or_ref == "Use the staging key"
    )));
    assert!(harness.has_text("Use the staging key"));
    assert!(harness.has_text(copy::ADDED));

    harness.click("context-kind-trigger");
    harness.click("context-kind-option-file");
    assert_eq!(
        harness.state().screens.workspace.panels.of(WORKSPACE).context.kind,
        ContextKind::File
    );
    harness.type_into("context-draft", "docs/keys.md");
    harness.click("context-add");
    let store = lock(&store);
    assert_eq!(store.attachments.len(), 2);
    assert_eq!(store.attachments[1].kind, "file");
    assert!(!store.attachments[1].pinned);
}

#[test]
fn remove_asks_first() {
    let (mut harness, store) = open(Store::busy(), Panel::Context, true);
    harness.click("context-2-remove");
    assert_eq!(asked(&harness, removes), 0);
    assert!(harness.has_text(copy::REMOVE_TITLE));
    harness.snapshot("context-remove-confirm");
    harness.click("prompt-confirm");
    assert_eq!(asked(&harness, removes), 1);
    assert!(!harness.has("context-2"));
    assert_eq!(lock(&store).attachments.len(), 2);
    assert!(harness.has_text(copy::REMOVED));
}
