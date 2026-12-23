use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Mods};

use super::super::Panel;
use super::super::tests::{Store, WORKSPACE, asked, field_name, lock, open, refuse, snapshots};
use crate::strings::todos as copy;

fn adds(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::AddTodo { .. })
}

#[test]
fn renders_empty_and_populated_in_dark_and_light() {
    snapshots(Store::empty, Panel::Todos, "todos-empty");
    snapshots(Store::busy, Panel::Todos, "todos");
}

#[test]
fn rows_say_what_they_are_without_ids_or_raw_statuses() {
    let (harness, _) = open(Store::busy(), Panel::Todos, true);
    let tree = harness.dump_tree("todos");
    let list = tree.find("todos").expect("the list");
    assert_eq!(list.role, "list");
    assert_eq!(list.name.as_deref(), Some(copy::LIST));
    let open_row = tree.find("todo-1").expect("an open todo");
    assert_eq!(open_row.role, "list-item");
    assert_eq!(
        open_row.name.as_deref(),
        Some(copy::row(copy::OPEN, "Cover the timeout path with a test").as_str())
    );
    let done = tree.find("todo-3").expect("a finished todo");
    assert!(done.name.as_deref().is_some_and(|name| name.starts_with(copy::DONE)));
    assert!(harness.has_text(copy::FROM_CHAT), "a todo an agent wrote down says so");
    assert!(!harness.texts().iter().any(|text| text.contains("#1") || text.contains("1766400000")));
    assert_eq!(field_name(&tree, "todo-draft"), Some(copy::NEW), "the input has a label");
    let feedback = tree.find("todos-feedback").expect("the feedback line");
    assert_eq!(feedback.role, "status");
}

#[test]
fn adding_a_todo_sends_it_once_and_lists_it() {
    let (mut harness, store) = open(Store::empty(), Panel::Todos, true);
    assert!(harness.has("todos-empty"));
    let add = harness.tree();
    assert!(add.find("todo-add").is_some_and(|add| add.has_state("disabled")), "nothing typed yet");
    harness.type_into("todo-draft", "  Write the migration  ");
    harness.click("todo-add");
    assert_eq!(asked(&harness, adds), 1);
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::AddTodo { workspace, text } if workspace == WORKSPACE && text == "Write the migration"
    )));
    assert_eq!(lock(&store).todos.len(), 1);
    assert!(harness.has_text("Write the migration"));
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).todos;
    assert_eq!(state.draft.text, "", "the field is cleared for the next one");
}

#[test]
fn return_adds_too_and_a_blank_field_adds_nothing() {
    let (mut harness, _) = open(Store::empty(), Panel::Todos, true);
    harness.click("todo-draft");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(asked(&harness, adds), 0);
    harness.type_into("todo-draft", "Ship it");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(asked(&harness, adds), 1);
    assert!(harness.has_text("Ship it"));
}

#[test]
fn a_refused_add_keeps_what_was_typed_and_says_why() {
    let (mut harness, _) = open(Store::busy(), Panel::Todos, true);
    refuse(&harness, adds);
    harness.type_into("todo-draft", "Keep me");
    harness.click("todo-add");
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).todos;
    assert_eq!(state.draft.text, "Keep me");
    let tree = harness.tree();
    let feedback = tree.find("todos-feedback").expect("the feedback line");
    assert!(
        feedback.names().iter().any(|name| name.contains("the database is locked"))
            || harness.texts().iter().any(|text| text.contains("the database is locked")),
        "{feedback:?}"
    );
    harness.snapshot("todos-add-failed");
}

#[test]
fn a_reread_that_fails_keeps_the_list_and_says_it_may_be_out_of_date() {
    let (mut harness, _) = open(Store::busy(), Panel::Todos, true);
    assert!(harness.has("todo-1"));
    refuse(&harness, |request| matches!(request, ArchcarRequest::ListTodos { .. }));
    // The panels' own part of a resync: the refusal above also stands in
    // for every other answer, so the rest of the app is left alone.
    harness.change(crate::screens::workspace::panels::on_resync);
    assert!(harness.has("todo-1"));
    assert!(harness.has("todos-stale"));
    assert!(harness.texts().iter().any(|text| text.contains("the database is locked")));
    harness.snapshot("todos-stale");
    harness.assert_accessible();
}
