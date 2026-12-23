use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;
use archductor_core::workspace_intel::ContextBriefing;
use rune::{Key, Mods};

use super::super::Panel;
use super::super::tests::{CHAT, Store, WORKSPACE, asked, field_name, lock, open, refuse, snapshots};
use crate::domain::ChatId;
use crate::domain::context::PERSON_SOURCE_REF;
use crate::screens::workspace::{ChatSummary, chat_tabs};
use crate::strings::summary as copy;
use crate::ui::AsyncAction;

fn saves(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::SaveSummary { .. })
}

fn task_updates(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::UpdateTask { .. })
}

#[test]
fn renders_empty_and_populated_in_dark_and_light() {
    snapshots(Store::empty, Panel::Summary, "summary-empty");
    snapshots(Store::busy, Panel::Summary, "summary");
}

#[test]
fn shows_who_wrote_it_the_current_chat_and_the_open_work_in_order() {
    let (harness, _) = open(Store::busy(), Panel::Summary, true);
    let tree = harness.dump_tree("summary");
    assert!(harness.has_text(copy::BY_AGENT));
    assert!(harness.has_text("Retry failed charges without double-charging."));
    // The current chat's part of the briefing, without its neighbours.
    assert!(harness.has_text("Asked to cover the timeout path. Touching src/retry.rs."));
    assert!(!harness.has_text("- one"));
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::GetContextBriefing { thread_id: Some(id), .. } if *id == CHAT.0
    )));
    let work = tree.find("summary-work").expect("the open work");
    assert_eq!(work.role, "list");
    let keys: Vec<&str> = work.children.iter().filter_map(|row| row.key.as_deref()).collect();
    assert_eq!(
        keys,
        ["work-task-2", "work-task-1", "work-task-3", "work-todo-1", "work-todo-2", "work-todo-3"],
        "blocked first, done last, tasks before todos"
    );
    assert!(harness.has_text(&copy::blocked_because("Waiting for the sandbox key")));
    assert!(harness.has_text(&copy::facts(&["Priya".to_owned(), "src/retry, tests".to_owned()])));
    let status = tree.find("task-1-status-trigger").expect("a task's status control");
    assert_eq!(
        status.name.as_deref(),
        Some(copy::status_of("Retry failed charges with backoff").as_str())
    );
    assert!(tree.find("todo-1-status").is_none(), "a todo's status cannot be changed");
    assert!(harness.has("summary-overlap-9-10"));
    assert!(harness.has_text(&copy::shared_files(2)));
    assert_eq!(tree.find("summary-feedback").map(|line| line.role.as_str()), Some("status"));
    for (key, name) in [("summary-refresh", copy::REFRESH), ("summary-edit", copy::EDIT)] {
        assert_eq!(tree.find(key).and_then(|button| button.name.as_deref()), Some(name));
    }
}

#[test]
fn editing_and_saving_the_summary_marks_it_as_a_persons() {
    let (mut harness, store) = open(Store::busy(), Panel::Summary, true);
    harness.click("summary-edit");
    let tree = harness.tree();
    assert_eq!(field_name(&tree, "summary-editor"), Some(copy::EDITOR), "the input has a label");
    assert_eq!(
        tree.find("summary-edit").and_then(|button| button.name.as_deref()),
        Some(copy::STOP_EDITING)
    );
    let seeded = &harness.state().screens.workspace.panels.of(WORKSPACE).summary;
    assert!(seeded.editor.as_ref().is_some_and(|edit| edit.text.starts_with("## Goal")));
    harness.snapshot("summary-editing");
    harness.assert_accessible();

    harness.click("summary-editor");
    harness.press(Key::Text("a".to_owned()), Mods { cmd: true, ..Mods::default() });
    harness.press(Key::Text("Retries are done. Next: the changelog.".to_owned()), Mods::default());
    harness.click("summary-save");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::SaveSummary { workspace, scope_type, scope_id: None, body_markdown, source_refs }
            if workspace == WORKSPACE
                && scope_type == "workspace"
                && body_markdown == "Retries are done. Next: the changelog."
                && source_refs == &[PERSON_SOURCE_REF.to_owned()]
    )));
    assert_eq!(
        lock(&store).summary.as_ref().map(|summary| summary.body_markdown.as_str()),
        Some("Retries are done. Next: the changelog.")
    );
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).summary;
    assert!(state.editor.is_none(), "the editor closes on save");
    assert!(harness.has_text("Retries are done. Next: the changelog."));
    assert!(harness.has_text(copy::BY_PERSON));
    assert!(harness.has_text(copy::SAVED));
}

#[test]
fn cancel_drops_the_edit_and_an_empty_save_is_refused_here() {
    let (mut harness, _) = open(Store::empty(), Panel::Summary, true);
    harness.click("summary-edit");
    harness.click("summary-save");
    assert_eq!(asked(&harness, saves), 0);
    assert!(harness.has_text(copy::NOTHING_TO_SAVE));
    harness.type_into("summary-editor", "half a thought");
    harness.click("summary-cancel");
    assert!(harness.state().screens.workspace.panels.of(WORKSPACE).summary.editor.is_none());
    assert_eq!(asked(&harness, saves), 0);
    assert!(harness.has("summary-empty"));
}

#[test]
fn a_draft_fills_the_editor_and_a_refused_save_keeps_the_text() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.click("summary-edit");
    harness.click("summary-draft");
    let text = |harness: &crate::testing::Harness| {
        let state = &harness.state().screens.workspace.panels.of(WORKSPACE).summary;
        state.editor.as_ref().map(|edit| edit.text.clone())
    };
    assert_eq!(text(&harness).as_deref(), Some("Drafted from the branch: backoff added, tests pending."));
    assert!(harness.has_text(copy::DRAFT_READY));
    refuse(&harness, saves);
    harness.click("summary-save");
    assert_eq!(text(&harness).as_deref(), Some("Drafted from the branch: backoff added, tests pending."));
    let state = &harness.state().screens.workspace.panels.of(WORKSPACE).summary;
    assert!(matches!(&state.action, AsyncAction::Failed(reason) if reason.contains("the database is locked")));
}

#[test]
fn refresh_says_whether_anything_changed() {
    let (mut harness, store) = open(Store::busy(), Panel::Summary, true);
    harness.click("summary-refresh");
    assert!(harness.has_text(copy::UP_TO_DATE));
    lock(&store).refresh_changes = true;
    harness.click("summary-refresh");
    assert!(harness.has_text(copy::REFRESHED));
    assert!(harness.has_text("Refreshed from the latest turn."));
    assert!(harness.has_text(copy::BY_DRAFT));
}

#[test]
fn a_tasks_status_changes_and_blocking_asks_why_in_a_dialog() {
    let (mut harness, store) = open(Store::busy(), Panel::Summary, true);
    harness.click("task-3-status-trigger");
    harness.click("task-3-status-option-done");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::UpdateTask { task_id: 3, update, .. }
            if update.status.as_deref() == Some("done") && update.blocked_reason.is_none()
    )));
    assert_eq!(lock(&store).tasks[2].status, "done");

    // Blocking a task that gives no reason asks for one first.
    let before = asked(&harness, task_updates);
    harness.click("task-1-status-trigger");
    harness.click("task-1-status-option-blocked");
    assert_eq!(asked(&harness, task_updates), before, "nothing is sent before the reason");
    assert!(harness.has_text(copy::BLOCKED_TITLE));
    harness.snapshot("summary-blocked-reason");
    harness.assert_accessible();
    harness.press(Key::Text("Needs the design review".to_owned()), Mods::default());
    harness.press(Key::Enter, Mods::default());
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::UpdateTask { task_id: 1, update, .. }
            if update.status.as_deref() == Some("blocked")
                && update.blocked_reason == Some(Some("Needs the design review".to_owned()))
    )));
    assert!(harness.has_text(&copy::blocked_because("Needs the design review")));

    // Leaving "blocked" clears the reason.
    harness.click("task-2-status-trigger");
    harness.click("task-2-status-option-in_progress");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::UpdateTask { task_id: 2, update, .. }
            if update.status.as_deref() == Some("in_progress") && update.blocked_reason == Some(None)
    )));
    assert_eq!(lock(&store).tasks[1].blocked_reason, None);
}

#[test]
fn with_no_chat_open_the_panel_says_so_and_asks_for_no_briefing() {
    let (mut harness, _) = open(Store::busy(), Panel::Timeline, true);
    harness.change(|app| {
        let daemon = app.daemon.identity();
        app.prefs.view_mut(&daemon).last_chats.clear();
    });
    let briefings = |request: &ArchcarRequest| matches!(request, ArchcarRequest::GetContextBriefing { .. });
    let before = asked(&harness, briefings);
    super::super::tests::pick(&mut harness, Panel::Summary);
    assert!(harness.has_text(copy::NO_CHAT));
    assert_eq!(asked(&harness, briefings), before);
}

#[test]
fn a_late_briefing_for_a_chat_left_behind_does_not_replace_the_current_ones() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.daemon.respond(|request| match request {
        ArchcarRequest::GetContextBriefing {
            workspace,
            thread_id,
        } => Some(ArchcarResponse::ContextBriefing {
            briefing: ContextBriefing {
                workspace: workspace.clone(),
                thread_id: *thread_id,
                body_markdown: format!("## Current chat\n\nChat {}.", thread_id.unwrap_or_default()),
                summary_ids: Vec::new(),
                task_ids: Vec::new(),
            },
        }),
        _ => None,
    });
    let workspace = harness
        .state()
        .inventory
        .workspace(WORKSPACE)
        .map(|facts| facts.id)
        .expect("the workspace");
    let (first, second) = (ChatId(8), ChatId(9));
    let daemon = harness.state().daemon.clone();
    daemon.park();
    for chat in [first, second] {
        harness.change(move |app| {
            let chats = app.screens.workspace.chats.entry(workspace).or_default();
            chats.threads = [CHAT, first, second]
                .into_iter()
                .map(|id| ChatSummary {
                    id,
                    title: String::new(),
                    agent: SessionKind::new("claude"),
                    model: None,
                    effort: None,
                    fast: false,
                })
                .collect();
            chat_tabs::update(app, chat_tabs::Msg::Select { workspace, chat });
            super::super::sync(app);
        });
    }
    // Newest first: the second chat's briefing lands before the first's.
    while daemon.release_newest() {
        harness.settle();
    }
    let summary = &harness.state().screens.workspace.panels.of(WORKSPACE).summary;
    assert_eq!(summary.chat_id, Some(second));
    assert_eq!(
        summary.chat.value().cloned().flatten().as_deref(),
        Some(format!("Chat {}.", second.0).as_str()),
        "the chat on show keeps its own context"
    );
}
