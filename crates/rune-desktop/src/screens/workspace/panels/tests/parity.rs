//! The parity sweep for the six side panels (PARITY.md Part 1 §1.5; appendix
//! A4 §7.2 to §7.7): one test for each thing the Electron panels did that
//! the panels' own tests do not already drive. The checklist that names the
//! test for every behaviour is `docs/rune/checklist/wp-30b/side-panels.md`.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;
use archductor_core::workspace_intel::{ContextAttachment, Summary};
use rune::{Key, Mods, TextEdit};

use super::super::{Panel, Panels, checkpoints, context, processes, summary, timeline, todos};
use super::store::{WHEN, attachment, summary as summary_of};
use super::{CHAT, Shared, Store, WORKSPACE, asked, lock, open, pick, refuse};
use crate::domain::ChatId;
use crate::domain::context::{ContextKind, PERSON_SOURCE_REF};
use crate::screens::workspace::workbench::{self, model::PanelId};
use crate::screens::workspace::{ChatSummary, chat_tabs};
use crate::strings::{
    checkpoints as checkpoint_copy, context as context_copy, panels as shared,
    processes as process_copy, summary as summary_copy, timeline as timeline_copy,
    todos as todo_copy,
};
use crate::testing::Harness;
use crate::ui::AsyncAction;
use crate::ui::overlay::PROMPT_KEY;

/// What the fake daemon says when `refuse` makes it turn a request down.
const REFUSAL: &str = "the database is locked";

/// Tall enough that nothing in a panel is scrolled out of reach of a click.
const TALL: f32 = 1600.0;

/// Picks out the request a case is about.
type Wanted = fn(&ArchcarRequest) -> bool;

fn lists_summaries(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListSummaries { .. })
}

fn lists_tasks(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListTasks { .. })
}

fn lists_todos(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListTodos { .. })
}

fn lists_overlaps(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListSessionOverlaps { .. })
}

fn briefings(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::GetContextBriefing { .. })
}

fn saves(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::SaveSummary { .. })
}

fn refreshes(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RefreshSummary { .. })
}

fn drafts(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::DraftSummary { .. })
}

fn task_updates(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::UpdateTask { .. })
}

fn lists_context(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListContextAttachments { .. })
}

fn context_adds(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::AddContextAttachment { .. })
}

fn context_removes(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RemoveContextAttachment { .. })
}

fn todo_adds(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::AddTodo { .. })
}

fn checkpoint_creates(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::CreateCheckpoint { .. })
}

fn restores(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RestoreCheckpoint { .. })
}

fn deletes(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::DeleteCheckpoint { .. })
}

fn compares(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::CompareCheckpoint { .. })
}

fn lists_processes(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::GetWorkspaceProcesses { .. })
}

fn reads_log(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::GetRunLog { .. })
}

fn runs(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RunWorkspaceScript { .. })
}

fn stops(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::StopWorkspaceScript { .. })
}

fn clean_ups(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::RecoverWorkspaceLifecycleJobs)
}

fn spotlight_starts(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::StartSpotlight { .. })
}

fn lists_timeline(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListWorkspaceTimeline { .. })
}

/// The workspace's panels, as the app holds them.
fn panels(harness: &Harness) -> &Panels {
    harness.state().screens.workspace.panels.of(WORKSPACE)
}

/// Change the workspace's panels the way an update function would.
fn set(harness: &mut Harness, change: impl FnOnce(&mut Panels)) {
    harness.change(|app| {
        if let Some(panels) = app.screens.workspace.panels.of_mut(WORKSPACE) {
            change(panels);
        }
    });
}

/// Put every panel back to before its first read, asking the daemon nothing.
fn forget(panels: &mut Panels) {
    // The chat the summary was read for stays, or the next tick reads it again.
    let chat_id = panels.summary.chat_id;
    panels.summary = summary::State { chat_id, ..summary::State::default() };
    panels.todos = todos::State::default();
    panels.checkpoints = checkpoints::State::default();
    panels.processes = processes::State::default();
    panels.timeline = timeline::State::default();
    panels.context = context::State::default();
}

/// [`open`], in a window tall enough to press what is low in a panel.
fn open_tall(store: Store, panel: Panel) -> (Harness, Shared) {
    let (mut harness, store) = open(store, panel, true);
    harness.resize(1280.0, TALL);
    (harness, store)
}

fn disabled(harness: &Harness, key: &str) -> bool {
    harness
        .tree()
        .find(key)
        .is_some_and(|node| node.has_state("disabled"))
}

fn prompt_is_open(harness: &Harness) -> bool {
    harness.state().overlays.is_open(PROMPT_KEY)
}

fn summary_updated() -> ArchcarEvent {
    ArchcarEvent::SummaryUpdated {
        workspace: WORKSPACE.to_owned(),
        summary_id: 1,
        scope_type: "workspace".to_owned(),
        scope_id: 0,
    }
}

// The host.

#[test]
fn the_workbench_draws_each_of_the_six_panels_and_not_a_stand_in() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    for (panel, id, key) in [
        (Panel::Summary, PanelId::Summary, "summary-refresh"),
        (Panel::Todos, PanelId::Todos, "todo-draft"),
        (Panel::Checkpoints, PanelId::Checkpoints, "checkpoint-draft"),
        (Panel::Processes, PanelId::Processes, "processes-run"),
        (Panel::Timeline, PanelId::Timeline, "timeline"),
        (Panel::Context, PanelId::Context, "context-draft"),
    ] {
        harness.change(|app| workbench::update(app, workbench::Msg::Reveal(id)));
        pick(&mut harness, panel);
        let texts = harness.texts();
        assert!(
            !texts.iter().any(|text| text.ends_with("will show here.")),
            "{panel:?} is a stand-in in the workbench: {texts:?}"
        );
        assert!(harness.has(key), "{panel:?} is not drawn: no {key}");
    }
}

// Summary.

#[test]
fn the_summary_shown_is_the_workspaces_own_and_not_a_chats() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.daemon.respond(|request| {
        lists_summaries(request).then(|| ArchcarResponse::Summaries {
            workspace: WORKSPACE.to_owned(),
            summaries: vec![
                Summary {
                    id: 2,
                    scope_type: "thread".to_owned(),
                    scope_id: CHAT.0,
                    ..summary_of("Only about one chat.", "archductor:agent")
                },
                summary_of("About the whole branch.", PERSON_SOURCE_REF),
            ],
        })
    });
    harness.dispatch(crate::update::Msg::Resync);
    assert!(harness.has_text("About the whole branch."));
    assert!(!harness.has_text("Only about one chat."));
    assert!(harness.has_text(summary_copy::BY_PERSON));
}

#[test]
fn the_status_line_says_when_the_summary_was_written_as_people_read_it() {
    let (harness, _) = open(Store::busy(), Panel::Summary, true);
    assert!(harness.has_text(summary_copy::BY_AGENT));
    let texts = harness.texts();
    assert!(harness.has_text(&crate::ui::ago(WHEN)), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.contains(WHEN)),
        "no raw times: {texts:?}"
    );
}

#[test]
fn the_summary_is_drawn_as_markdown_and_not_as_it_was_typed() {
    let mut store = Store::busy();
    store.summary = Some(summary_of(
        "## Goal\n\n- Retry **failed** charges\n- Keep `attempt` small",
        "archductor:agent",
    ));
    let (harness, _) = open(store, Panel::Summary, true);
    let texts = harness.texts();
    assert!(texts.iter().any(|text| text.contains("Retry")), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.starts_with("## Goal")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("**failed**")),
        "emphasis is shown with its marks: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("`attempt`")),
        "code is shown with its marks: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.starts_with("- Retry")),
        "a list item is shown with its dash: {texts:?}"
    );
}

#[test]
fn refresh_asks_for_the_workspace_summary_reads_it_again_and_shows_a_refusal() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    let before = asked(&harness, lists_summaries);
    harness.click("summary-refresh");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::RefreshSummary { workspace, scope_type, scope_id: None }
            if workspace == WORKSPACE && scope_type == "workspace"
    )));
    assert_eq!(
        asked(&harness, lists_summaries),
        before + 1,
        "the summary is read again"
    );

    refuse(&harness, refreshes);
    harness.click("summary-refresh");
    assert_eq!(
        panels(&harness).summary.action,
        AsyncAction::Failed(summary_copy::not_refreshed(REFUSAL))
    );
    assert!(harness.has_text(&summary_copy::not_refreshed(REFUSAL)));
    assert!(
        harness.has_text("Retry failed charges without double-charging."),
        "what was there stays"
    );
}

#[test]
fn pressing_edit_again_closes_the_editor_and_drops_what_was_typed() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.click("summary-edit");
    harness.type_into("summary-editor", " A stray thought. ");
    let typed = panels(&harness)
        .summary
        .editor
        .as_ref()
        .map(|edit| edit.text.clone());
    assert!(typed.is_some_and(|text| text.contains("A stray thought.")));

    harness.click("summary-edit");
    assert!(panels(&harness).summary.editor.is_none());
    assert_eq!(asked(&harness, saves), 0, "nothing is saved by closing");
    assert!(harness.has_text("Retry failed charges without double-charging."));

    // Opening it again starts from what is saved, not from what was dropped.
    harness.click("summary-edit");
    let seeded = panels(&harness)
        .summary
        .editor
        .as_ref()
        .map(|edit| edit.text.clone());
    assert!(
        seeded
            .as_deref()
            .is_some_and(|text| text.starts_with("## Goal") && !text.contains("stray")),
        "{seeded:?}"
    );
}

#[test]
fn saving_trims_the_text_and_spaces_alone_are_not_saved() {
    let (mut harness, _) = open(Store::empty(), Panel::Summary, true);
    harness.click("summary-edit");
    harness.type_into("summary-editor", "   ");
    harness.click("summary-save");
    assert_eq!(asked(&harness, saves), 0);
    assert!(harness.has_text(summary_copy::NOTHING_TO_SAVE));

    harness.type_into("summary-editor", "Ship the retry.");
    harness.click("summary-save");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::SaveSummary { body_markdown, .. } if body_markdown == "Ship the retry."
    )));
    assert_eq!(asked(&harness, saves), 1);
}

#[test]
fn a_draft_is_asked_for_the_workspace_and_a_refusal_keeps_what_was_typed() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.click("summary-edit");
    refuse(&harness, drafts);
    harness.click("summary-draft");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::DraftSummary { workspace, session_id: None } if workspace == WORKSPACE
    )));
    let state = &panels(&harness).summary;
    assert_eq!(
        state.action,
        AsyncAction::Failed(summary_copy::not_drafted(REFUSAL))
    );
    assert!(
        state
            .editor
            .as_ref()
            .is_some_and(|edit| edit.text.starts_with("## Goal")),
        "the editor keeps its text"
    );
}

#[test]
fn while_the_summary_works_it_says_what_it_is_doing_and_takes_no_second_press() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.click("summary-edit");
    for (job, words) in [
        (summary::Job::Refresh, summary_copy::REFRESHING),
        (summary::Job::Draft, summary_copy::DRAFTING),
        (summary::Job::Save, summary_copy::SAVING),
        (summary::Job::Task, summary_copy::UPDATING),
    ] {
        set(&mut harness, |panels| {
            panels.summary.action = AsyncAction::Busy;
            panels.summary.job = job;
        });
        assert!(harness.has_text(words), "{job:?}");
        for key in ["summary-refresh", "summary-save", "summary-draft"] {
            assert!(disabled(&harness, key), "{key} while {job:?}");
        }
    }
    assert!(
        !harness.has("task-3-status-trigger"),
        "a status cannot be changed meanwhile"
    );
    harness.change(|app| {
        summary::update(app, WORKSPACE, summary::Msg::Refresh);
        summary::update(app, WORKSPACE, summary::Msg::Draft);
        summary::update(app, WORKSPACE, summary::Msg::Save);
    });
    assert_eq!(
        asked(&harness, refreshes) + asked(&harness, drafts) + asked(&harness, saves),
        0
    );
}

#[test]
fn a_chat_with_nothing_kept_yet_says_so() {
    let (harness, _) = open(Store::empty(), Panel::Summary, true);
    assert!(
        asked(&harness, briefings) > 0,
        "the chat's briefing was read"
    );
    assert!(harness.has("summary-chat-empty"));
    assert!(harness.has_text(summary_copy::NO_CHAT_CONTEXT));
    assert!(!harness.has("summary-no-chat"));
}

#[test]
fn showing_another_chat_reads_that_chats_context() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    let workspace = harness
        .state()
        .inventory
        .workspace(WORKSPACE)
        .map(|facts| facts.id)
        .expect("the workspace");
    let other = ChatId(8);
    harness.change(|app| {
        let chats = app.screens.workspace.chats.entry(workspace).or_default();
        chats.threads = [CHAT, other]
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
        chat_tabs::update(
            app,
            chat_tabs::Msg::Select {
                workspace,
                chat: other,
            },
        );
    });
    let daemon = harness.state().daemon.identity();
    assert_eq!(
        harness
            .state()
            .prefs
            .view(&daemon)
            .last_chats
            .get(&workspace),
        Some(&other),
        "the other chat is on show"
    );
    assert!(
        asked(&harness, |request| matches!(
            request,
            ArchcarRequest::GetContextBriefing {
                thread_id: Some(8),
                ..
            }
        )) > 0,
        "the Current chat section still shows the chat that was left"
    );
    assert_eq!(panels(&harness).summary.chat_id, Some(other));
}

#[test]
fn todos_join_the_open_work_as_to_do_or_done_and_overlaps_name_both_sessions() {
    let (harness, _) = open(Store::busy(), Panel::Summary, true);
    let tree = harness.tree();
    let named = |key: &str| tree.find(key).and_then(|row| row.name.clone());
    let row = |status: &str, title: &str| {
        Some(summary_copy::facts(&[status.to_owned(), title.to_owned()]))
    };
    assert_eq!(
        named("work-todo-1"),
        row(summary_copy::TO_DO, "Cover the timeout path with a test")
    );
    assert_eq!(
        named("work-todo-3"),
        row(summary_copy::DONE, "Rename the config key")
    );
    assert_eq!(
        named("work-task-2"),
        row(summary_copy::BLOCKED, "Run against the sandbox")
    );
    assert_eq!(
        named("work-task-1"),
        row(
            summary_copy::IN_PROGRESS,
            "Retry failed charges with backoff"
        )
    );
    assert!(
        harness.has_text(summary_copy::FROM_CHAT),
        "a todo an agent wrote down says so"
    );
    // A section's heading is drawn in capitals.
    assert!(harness.has_text(&summary_copy::OVERLAPS.to_uppercase()));
    assert!(harness.has_text(&summary_copy::overlap("Backoff", "Timeout tests")));
}

#[test]
fn backing_out_of_the_blocked_question_or_leaving_it_blank_changes_nothing() {
    let (mut harness, store) = open_tall(Store::busy(), Panel::Summary);
    harness.click("task-3-status-trigger");
    for status in ["todo", "in_progress", "blocked", "review", "done"] {
        assert!(
            harness.has(&format!("task-3-status-option-{status}")),
            "{status} is offered"
        );
    }
    harness.click("task-3-status-option-blocked");
    assert!(prompt_is_open(&harness));
    assert!(disabled(&harness, "prompt-confirm"), "a reason is needed");
    harness.press(Key::Enter, Mods::default());
    assert!(prompt_is_open(&harness), "a blank reason is not accepted");
    assert_eq!(asked(&harness, task_updates), 0);

    harness.press(Key::Escape, Mods::default());
    assert!(!prompt_is_open(&harness));
    assert_eq!(asked(&harness, task_updates), 0);
    assert_eq!(lock(&store).tasks[2].status, "todo");
    assert_eq!(
        harness
            .tree()
            .find("work-task-3")
            .and_then(|row| row.name.clone()),
        Some(summary_copy::facts(&[
            summary_copy::TO_DO.to_owned(),
            "Write the changelog entry".to_owned()
        ])),
        "the row still says what the daemon holds"
    );
}

#[test]
fn blocking_a_task_that_already_says_why_asks_nothing() {
    let mut store = Store::busy();
    store.tasks[2].blocked_reason = Some("Waiting on legal".to_owned());
    let (mut harness, store) = open_tall(store, Panel::Summary);
    assert!(harness.has_text(&summary_copy::blocked_because("Waiting on legal")));
    harness.click("task-3-status-trigger");
    harness.click("task-3-status-option-blocked");
    assert!(!prompt_is_open(&harness));
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::UpdateTask { workspace, task_id: 3, update }
            if workspace == WORKSPACE
                && update.status.as_deref() == Some("blocked")
                && update.blocked_reason.is_none()
    )));
    assert_eq!(lock(&store).tasks[2].status, "blocked");
}

#[test]
fn a_refused_status_change_says_why_and_the_work_is_read_again() {
    let (mut harness, store) = open_tall(Store::busy(), Panel::Summary);
    refuse(&harness, task_updates);
    let before = asked(&harness, lists_tasks);
    harness.click("task-3-status-trigger");
    harness.click("task-3-status-option-done");
    assert_eq!(asked(&harness, task_updates), 1);
    assert_eq!(
        panels(&harness).summary.action,
        AsyncAction::Failed(summary_copy::not_updated(REFUSAL))
    );
    assert!(harness.has_text(&summary_copy::not_updated(REFUSAL)));
    assert_eq!(asked(&harness, lists_tasks), before + 1);
    assert_eq!(lock(&store).tasks[2].status, "todo");
    assert_eq!(
        harness
            .tree()
            .find("work-task-3")
            .and_then(|row| row.name.clone()),
        Some(summary_copy::facts(&[
            summary_copy::TO_DO.to_owned(),
            "Write the changelog entry".to_owned()
        ]))
    );
}

#[test]
fn a_branch_with_no_summary_work_or_overlaps_says_so_and_leaves_overlaps_out() {
    let (harness, _) = open(Store::empty(), Panel::Summary, true);
    for author in [
        summary_copy::BY_AGENT,
        summary_copy::BY_PERSON,
        summary_copy::BY_DRAFT,
    ] {
        assert!(
            !harness.has_text(author),
            "nobody wrote a summary that is not there"
        );
    }
    assert!(harness.has("summary-empty"));
    assert!(harness.has("summary-work-empty"));
    assert!(harness.has_text(summary_copy::NO_WORK));
    assert!(!harness.has("summary-overlaps"));
    assert!(!harness.has_text(&summary_copy::OVERLAPS.to_uppercase()));
}

#[test]
fn news_of_the_summary_rereads_all_the_panel_shows_and_a_failed_reread_keeps_it() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    let reads: [(&str, Wanted); 5] = [
        ("summaries", lists_summaries),
        ("tasks", lists_tasks),
        ("todos", lists_todos),
        ("overlaps", lists_overlaps),
        ("the chat's briefing", briefings),
    ];
    let before = reads.map(|(_, wanted)| asked(&harness, wanted));
    harness.emit(summary_updated());
    for ((name, wanted), before) in reads.into_iter().zip(before) {
        assert_eq!(asked(&harness, wanted), before + 1, "{name}");
    }

    refuse(&harness, lists_summaries);
    harness.emit(summary_updated());
    assert!(harness.has_text("Retry failed charges without double-charging."));
    assert!(harness.has("summary-stale"));
    assert!(harness.has_text(&shared::stale(REFUSAL)));
}

// Context.

#[test]
fn return_adds_an_unpinned_note_and_the_list_is_read_again() {
    let mut store = Store::empty();
    store.attachments.push(ContextAttachment {
        source: "archivum".to_owned(),
        ..attachment(3, "memory", "From the memory service", false)
    });
    let (mut harness, store) = open(store, Panel::Context, true);
    assert!(
        harness.has("context-empty"),
        "another source's entry does not count"
    );
    assert!(harness.has_text(context_copy::DETAIL));
    assert_eq!(panels(&harness).context.kind, ContextKind::Note);

    let before = asked(&harness, lists_context);
    harness.type_into("context-draft", "  Ask before touching billing  ");
    harness.press(Key::Enter, Mods::default());
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::AddContextAttachment { workspace, source, kind, body_or_ref, pinned: false, .. }
            if workspace == WORKSPACE
                && source == "local"
                && kind == "note"
                && body_or_ref == "Ask before touching billing"
    )));
    assert_eq!(asked(&harness, context_adds), 1);
    assert_eq!(asked(&harness, lists_context), before + 1);
    assert_eq!(
        panels(&harness).context.draft.text,
        "",
        "the field is cleared for the next one"
    );
    let added = lock(&store).attachments[1].id;
    assert!(harness.has(&format!("context-{added}")));
    assert!(harness.has_text("Ask before touching billing"));
    assert!(!harness.has_text(context_copy::PINNED));
}

#[test]
fn every_kind_is_offered_and_sent_as_the_daemon_names_it() {
    let (mut harness, _) = open(Store::empty(), Panel::Context, true);
    harness.click("context-kind-trigger");
    for kind in ["note", "file", "summary", "context_pack", "memory"] {
        assert!(
            harness.has(&format!("context-kind-option-{kind}")),
            "{kind} is offered"
        );
    }
    harness.click("context-kind-option-context_pack");
    assert_eq!(panels(&harness).context.kind, ContextKind::ContextPack);
    harness.type_into("context-draft", "packs/retry.md");
    harness.click("context-add");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::AddContextAttachment { kind, body_or_ref, pinned: false, .. }
            if kind == "context_pack" && body_or_ref == "packs/retry.md"
    )));
}

#[test]
fn nothing_typed_adds_nothing_to_the_context() {
    let (mut harness, _) = open(Store::empty(), Panel::Context, true);
    for key in ["context-add", "context-add-pinned"] {
        assert!(disabled(&harness, key), "{key} with an empty field");
    }
    harness.type_into("context-draft", "   ");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(asked(&harness, context_adds), 0);
    for key in ["context-add", "context-add-pinned"] {
        assert!(disabled(&harness, key), "{key} with only spaces");
    }
}

#[test]
fn a_refused_add_keeps_the_text_and_a_refused_remove_keeps_the_entry() {
    let (mut harness, store) = open(Store::busy(), Panel::Context, true);
    refuse(&harness, context_adds);
    harness.type_into("context-draft", "Keep me");
    harness.click("context-add-pinned");
    let state = &panels(&harness).context;
    assert_eq!(state.draft.text, "Keep me");
    assert_eq!(
        state.action,
        AsyncAction::Failed(context_copy::not_added(REFUSAL))
    );
    assert!(harness.has_text(&context_copy::not_added(REFUSAL)));

    refuse(&harness, context_removes);
    harness.click("context-1-remove");
    harness.click("prompt-confirm");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::RemoveContextAttachment { workspace, attachment_id: 1 } if workspace == WORKSPACE
    )));
    assert!(harness.has("context-1"), "still listed");
    assert_eq!(lock(&store).attachments.len(), 3);
    assert_eq!(
        panels(&harness).context.action,
        AsyncAction::Failed(context_copy::not_removed(REFUSAL))
    );
}

#[test]
fn backing_out_of_remove_keeps_the_entry_and_rows_say_what_they_are() {
    let (mut harness, store) = open(Store::busy(), Panel::Context, true);
    assert!(harness.has_text(context_copy::FILE), "the kind, in words");
    assert!(harness.has_text("docs/retry-policy.md"));
    assert!(harness.has_text("Payments must never retry a declined card."));
    harness.click("context-2-remove");
    assert!(prompt_is_open(&harness));
    harness.press(Key::Escape, Mods::default());
    assert!(!prompt_is_open(&harness));
    assert_eq!(asked(&harness, context_removes), 0);
    assert!(harness.has("context-2"));
    assert_eq!(lock(&store).attachments.len(), 3);
}

#[test]
fn context_and_todos_are_read_when_shown_and_not_on_other_news() {
    let (mut harness, _) = open(Store::busy(), Panel::Context, true);
    let news = |harness: &mut Harness| {
        harness.emit(ArchcarEvent::WorkspaceGitChanged {
            workspace: WORKSPACE.to_owned(),
        });
        harness.emit(summary_updated());
        harness.emit(ArchcarEvent::TaskUpdated {
            workspace: WORKSPACE.to_owned(),
            task_id: 1,
            status: "done".to_owned(),
        });
    };
    let before = asked(&harness, lists_context);
    news(&mut harness);
    assert_eq!(asked(&harness, lists_context), before);

    pick(&mut harness, Panel::Todos);
    let before = asked(&harness, lists_todos);
    news(&mut harness);
    assert_eq!(asked(&harness, lists_todos), before);
}

// Todos.

#[test]
fn adding_a_todo_reads_the_list_again_and_rows_cannot_be_pressed() {
    let (mut harness, _) = open(Store::busy(), Panel::Todos, true);
    let tree = harness.tree();
    let list = tree.find("todos").expect("the list");
    assert!(
        list.walk().all(|node| !node.can("click")),
        "a todo is only read: {list:?}"
    );
    assert!(harness.has_text(&crate::ui::ago(WHEN)));

    let before = asked(&harness, lists_todos);
    harness.type_into("todo-draft", "Write the migration");
    harness.click("todo-add");
    assert_eq!(asked(&harness, todo_adds), 1);
    assert_eq!(asked(&harness, lists_todos), before + 1);
}

// Checkpoints.

#[test]
fn the_create_button_creates_and_a_blank_message_creates_nothing() {
    let (mut harness, _) = open(Store::empty(), Panel::Checkpoints, true);
    assert!(harness.has("checkpoints-empty"));
    assert!(harness.has_text(checkpoint_copy::EMPTY));
    harness.click("checkpoint-draft");
    harness.press(Key::Enter, Mods::default());
    harness.type_into("checkpoint-draft", "   ");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(asked(&harness, checkpoint_creates), 0);
    assert!(disabled(&harness, "checkpoint-create"));

    harness.type_into("checkpoint-draft", "Before the migration");
    harness.click("checkpoint-create");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::CreateCheckpoint { workspace, message }
            if workspace == WORKSPACE && message == "Before the migration"
    )));
    assert_eq!(asked(&harness, checkpoint_creates), 1);
    assert!(harness.has_text(&checkpoint_copy::created("Before the migration")));
    assert!(!harness.has("checkpoints-empty"));
}

#[test]
fn a_refused_create_keeps_the_message_and_a_refused_restore_says_why() {
    let (mut harness, _) = open(Store::busy(), Panel::Checkpoints, true);
    refuse(&harness, checkpoint_creates);
    harness.type_into("checkpoint-draft", "Keep me");
    harness.press(Key::Enter, Mods::default());
    let state = &panels(&harness).checkpoints;
    assert_eq!(state.draft.text, "Keep me");
    assert_eq!(
        state.action,
        AsyncAction::Failed(checkpoint_copy::not_created(REFUSAL))
    );
    assert!(harness.has_text(&checkpoint_copy::not_created(REFUSAL)));

    refuse(&harness, restores);
    harness.click("checkpoint-1-restore");
    harness.click("prompt-confirm");
    assert_eq!(asked(&harness, restores), 1);
    assert_eq!(
        panels(&harness).checkpoints.action,
        AsyncAction::Failed(checkpoint_copy::not_restored(REFUSAL))
    );
    assert!(harness.has_text(&checkpoint_copy::not_restored(REFUSAL)));
}

#[test]
fn compare_asks_for_that_checkpoint_shows_its_lines_and_a_refusal_says_why() {
    let (mut harness, _) = open(Store::busy(), Panel::Checkpoints, true);
    assert!(
        harness.has_text(&crate::ui::ago(WHEN)),
        "a row says when it was made"
    );
    harness.click("checkpoint-2-compare");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::CompareCheckpoint { workspace, checkpoint_id: 2 } if workspace == WORKSPACE
    )));
    let texts = harness.texts();
    for line in ["-    attempt(1);", "+    attempt(3);", "@@ -1,3 +1,3 @@"] {
        assert!(
            texts.iter().any(|text| text == line),
            "{line:?} in {texts:?}"
        );
    }
    harness.click("checkpoint-2-compare");

    refuse(&harness, compares);
    harness.click("checkpoint-1-compare");
    assert!(harness.has("checkpoint-1-comparison"));
    assert!(harness.has_text(&checkpoint_copy::not_compared(REFUSAL)));
    assert!(
        !harness.has_text(checkpoint_copy::NO_DIFFERENCES),
        "a failure is not shown as no differences"
    );
}

#[test]
fn backing_out_of_delete_keeps_the_checkpoint_and_confirming_names_it_to_the_daemon() {
    let (mut harness, store) = open(Store::busy(), Panel::Checkpoints, true);
    harness.change(|app| checkpoints::update(app, WORKSPACE, checkpoints::Msg::AskDelete(2)));
    assert!(prompt_is_open(&harness));
    harness.press(Key::Escape, Mods::default());
    assert_eq!(asked(&harness, deletes), 0);
    assert!(harness.has("checkpoint-2"));
    assert_eq!(lock(&store).checkpoints.len(), 2);

    harness.change(|app| checkpoints::update(app, WORKSPACE, checkpoints::Msg::AskDelete(2)));
    harness.click("prompt-confirm");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::DeleteCheckpoint { workspace, checkpoint_id: 2 } if workspace == WORKSPACE
    )));
}

#[test]
fn a_long_comparison_shows_its_first_lines_and_says_how_many_are_left_out() {
    let mut store = Store::busy();
    let lines: Vec<String> = (1..=403).map(|line| format!("+line {line}")).collect();
    store.diff = lines.join("\n");
    let (mut harness, _) = open(store, Panel::Checkpoints, true);
    harness.click("checkpoint-2-compare");
    assert!(harness.has_text("+line 400"));
    assert!(!harness.has_text("+line 401"));
    assert!(harness.has_text(&checkpoint_copy::more_lines(3)));
}

// Processes.

#[test]
fn run_and_stop_name_the_workspace_and_read_the_list_and_the_output_again() {
    let (mut harness, _) = open_tall(Store::busy(), Panel::Processes);
    let (list, log) = (asked(&harness, lists_processes), asked(&harness, reads_log));
    harness.click("processes-run");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::RunWorkspaceScript { workspace } if workspace == WORKSPACE
    )));
    assert_eq!(asked(&harness, lists_processes), list + 1);
    assert_eq!(asked(&harness, reads_log), log + 1);

    harness.click("processes-stop");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::StopWorkspaceScript { workspace } if workspace == WORKSPACE
    )));
    assert_eq!(asked(&harness, stops), 1);
    assert_eq!(asked(&harness, lists_processes), list + 2);
}

#[test]
fn a_run_that_does_not_start_or_stop_says_why() {
    let (mut harness, _) = open_tall(Store::busy(), Panel::Processes);
    refuse(&harness, runs);
    harness.click("processes-run");
    assert_eq!(
        panels(&harness).processes.action,
        AsyncAction::Failed(process_copy::not_started(REFUSAL))
    );
    assert!(harness.has_text(&process_copy::not_started(REFUSAL)));
    assert!(!harness.has("process-run-4"), "nothing new is listed");

    // Nothing is running, so the Stop button is off; the daemon is asked the
    // way the button would ask it.
    refuse(&harness, stops);
    harness.change(|app| processes::update(app, WORKSPACE, processes::Msg::Stop));
    assert_eq!(
        panels(&harness).processes.action,
        AsyncAction::Failed(process_copy::not_stopped(REFUSAL))
    );
    assert!(harness.has_text(&process_copy::not_stopped(REFUSAL)));
}

#[test]
fn refreshing_the_output_reads_the_log_alone_and_shows_what_is_new() {
    let (mut harness, store) = open_tall(Store::busy(), Panel::Processes);
    let (list, log) = (asked(&harness, lists_processes), asked(&harness, reads_log));
    lock(&store).log = "rebuilt in 80 ms\n".to_owned();
    harness.click("processes-refresh-log");
    assert_eq!(asked(&harness, reads_log), log + 1);
    assert_eq!(asked(&harness, lists_processes), list);
    let texts = harness.texts();
    assert!(
        texts.iter().any(|text| text.contains("rebuilt in 80 ms")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("ready in 412 ms")),
        "{texts:?}"
    );
}

#[test]
fn clean_up_asks_once_says_when_nothing_was_stale_reads_again_and_shows_a_refusal() {
    let (mut harness, _) = open_tall(Store::busy(), Panel::Processes);
    harness.daemon.respond(|request| {
        clean_ups(request).then_some(ArchcarResponse::WorkspaceLifecycleRecovery {
            recovered: 0,
            reconciled_processes: 0,
        })
    });
    let (list, log) = (asked(&harness, lists_processes), asked(&harness, reads_log));
    harness.click("processes-clean-up");
    assert_eq!(asked(&harness, clean_ups), 1);
    assert!(harness.has_text(process_copy::NOTHING_STALE));
    assert_eq!(asked(&harness, lists_processes), list + 1);
    assert_eq!(asked(&harness, reads_log), log + 1);

    refuse(&harness, clean_ups);
    harness.click("processes-clean-up");
    assert_eq!(
        panels(&harness).processes.action,
        AsyncAction::Failed(process_copy::not_cleaned_up(REFUSAL))
    );
    assert!(harness.has_text(&process_copy::not_cleaned_up(REFUSAL)));
}

#[test]
fn spotlight_stops_cleanly_and_a_start_that_fails_says_why() {
    let mut store = Store::busy();
    store.spotlight = true;
    let (mut harness, store) = open_tall(store, Panel::Processes);
    assert!(
        harness.has_text(process_copy::SPOTLIGHT_ON),
        "read from the daemon"
    );
    harness.click("processes-spotlight");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::StopSpotlight { workspace } if workspace == WORKSPACE
    )));
    assert!(!lock(&store).spotlight);
    assert!(harness.has_text(process_copy::SPOTLIGHT_OFF));
    assert!(harness.has_text(process_copy::SPOTLIGHT_STOPPED));
    assert_eq!(
        harness
            .tree()
            .find("processes-spotlight")
            .and_then(|button| button.name.clone()),
        Some(process_copy::START_SPOTLIGHT.to_owned())
    );

    refuse(&harness, spotlight_starts);
    harness.click("processes-spotlight");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::StartSpotlight { workspace } if workspace == WORKSPACE
    )));
    assert_eq!(
        panels(&harness).processes.action,
        AsyncAction::Failed(process_copy::spotlight_failed(REFUSAL))
    );
    assert!(harness.has_text(process_copy::SPOTLIGHT_OFF), "still off");
}

#[test]
fn a_long_log_shows_its_last_lines_and_says_how_many_came_before() {
    let mut store = Store::busy();
    let lines: Vec<String> = (1..=305).map(|line| format!("line {line}")).collect();
    store.log = lines.join("\n");
    let (harness, _) = open(store, Panel::Processes, true);
    assert!(harness.has_text(&process_copy::earlier_lines(5)));
    let texts = harness.texts();
    let shown = texts
        .iter()
        .find(|text| text.ends_with("line 305"))
        .expect("the end of the log");
    assert!(shown.starts_with("line 6\n"), "the first five are left out");
}

// Timeline.

#[test]
fn the_timeline_is_read_for_this_workspace_says_when_and_is_only_read() {
    let (harness, _) = open(Store::busy(), Panel::Timeline, true);
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::ListWorkspaceTimeline { workspace } if workspace == WORKSPACE
    )));
    let tree = harness.tree();
    let list = tree.find("timeline").expect("the list");
    assert!(
        list.walk().all(|node| !node.can("click")),
        "an event is only read: {list:?}"
    );
    assert!(harness.has_text("Add backoff to the retry loop"));
    assert!(harness.has_text(timeline_copy::COMMIT));
    assert!(harness.has_text(&crate::ui::ago(WHEN)));
}

#[test]
fn a_workspace_nothing_has_happened_in_says_so() {
    let (harness, _) = open(Store::empty(), Panel::Timeline, true);
    assert!(asked(&harness, lists_timeline) > 0);
    assert!(harness.has("timeline-empty"));
    assert!(harness.has_text(timeline_copy::EMPTY));
    assert!(!harness.has("timeline"));
}

// What every panel does while it reads, and when a read fails.

#[test]
fn every_panel_says_it_is_loading_until_its_first_answer() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    for (panel, keys) in [
        (Panel::Summary, ["summary-loading", "summary-work-loading"]),
        (Panel::Todos, ["todos-loading", "todos-loading"]),
        (
            Panel::Checkpoints,
            ["checkpoints-loading", "checkpoints-loading"],
        ),
        (
            Panel::Processes,
            ["processes-loading", "processes-log-loading"],
        ),
        (Panel::Timeline, ["timeline-loading", "timeline-loading"]),
        (Panel::Context, ["context-loading", "context-loading"]),
    ] {
        pick(&mut harness, panel);
        set(&mut harness, forget);
        for key in keys {
            assert!(harness.has(key), "{panel:?}: {key}");
        }
        assert!(harness.has_text(shared::LOADING), "{panel:?}");
        assert_eq!(
            harness.tree().find(keys[0]).map(|node| node.role.clone()),
            Some("status".to_owned())
        );
    }
}

#[test]
fn a_first_read_that_fails_says_why_and_can_be_tried_again() {
    let cases: [(Panel, Wanted, &str); 8] = [
        (Panel::Summary, lists_summaries, "summary-failed"),
        (Panel::Summary, lists_tasks, "summary-work-failed"),
        (Panel::Summary, briefings, "summary-chat-failed"),
        (Panel::Todos, lists_todos, "todos-failed"),
        (Panel::Processes, lists_processes, "processes-failed"),
        (Panel::Processes, reads_log, "processes-log-failed"),
        (Panel::Timeline, lists_timeline, "timeline-failed"),
        (Panel::Context, lists_context, "context-failed"),
    ];
    for (panel, fails, key) in cases {
        let elsewhere = if panel == Panel::Timeline {
            Panel::Context
        } else {
            Panel::Timeline
        };
        let (mut harness, _) = open_tall(Store::busy(), elsewhere);
        // Whatever was read on the way in is put aside, so this is a first
        // read.
        set(&mut harness, forget);
        refuse(&harness, fails);
        pick(&mut harness, panel);
        assert!(harness.has(key), "{key}");
        let texts = harness.texts();
        assert!(
            texts.iter().any(|text| text.contains(REFUSAL)),
            "{key}: {texts:?}"
        );
        let before = asked(&harness, fails);
        harness.click(&format!("{key}-retry"));
        assert_eq!(asked(&harness, fails), before + 1, "{key}");
        assert!(harness.has(key), "{key}: still refused, still said");
    }
}

#[test]
fn the_other_panels_say_what_they_are_doing_and_take_no_second_press() {
    let (mut harness, _) = open(Store::busy(), Panel::Todos, true);
    set(&mut harness, |panels| {
        panels.todos.draft = TextEdit::new("Half typed");
        panels.todos.adding = AsyncAction::Busy;
    });
    assert!(harness.has_text(todo_copy::ADDING));
    assert!(disabled(&harness, "todo-add"));
    harness.change(|app| todos::update(app, WORKSPACE, todos::Msg::Add));
    assert_eq!(asked(&harness, todo_adds), 0);

    pick(&mut harness, Panel::Checkpoints);
    set(&mut harness, |panels| {
        panels.checkpoints.draft = TextEdit::new("Half typed");
        panels.checkpoints.action = AsyncAction::Busy;
    });
    assert!(harness.has_text(checkpoint_copy::WORKING));
    for key in [
        "checkpoint-create",
        "checkpoint-2-compare",
        "checkpoint-2-restore",
        "checkpoint-2-delete",
    ] {
        assert!(disabled(&harness, key), "{key}");
    }
    harness.change(|app| {
        checkpoints::update(app, WORKSPACE, checkpoints::Msg::Create);
        checkpoints::update(app, WORKSPACE, checkpoints::Msg::Restore(2));
        checkpoints::update(app, WORKSPACE, checkpoints::Msg::Delete(2));
    });
    assert_eq!(
        asked(&harness, checkpoint_creates) + asked(&harness, restores) + asked(&harness, deletes),
        0
    );

    pick(&mut harness, Panel::Context);
    for (removing, words) in [
        (false, context_copy::ADDING),
        (true, context_copy::REMOVING),
    ] {
        set(&mut harness, |panels| {
            panels.context.draft = TextEdit::new("Half typed");
            panels.context.action = AsyncAction::Busy;
            panels.context.removing = removing;
        });
        assert!(harness.has_text(words));
        for key in ["context-add", "context-add-pinned", "context-1-remove"] {
            assert!(disabled(&harness, key), "{key}");
        }
    }
    harness.change(|app| {
        context::update(app, WORKSPACE, context::Msg::Add { pinned: true });
        context::update(app, WORKSPACE, context::Msg::Remove(1));
    });
    assert_eq!(
        asked(&harness, context_adds) + asked(&harness, context_removes),
        0
    );

    pick(&mut harness, Panel::Processes);
    for (job, words) in [
        (processes::Job::Run, process_copy::STARTING),
        (processes::Job::Stop, process_copy::STOPPING),
        (processes::Job::Spotlight, checkpoint_copy::WORKING),
        (processes::Job::CleanUp, process_copy::CLEANING_UP),
    ] {
        set(&mut harness, |panels| {
            panels.processes.action = AsyncAction::Busy;
            panels.processes.job = job;
        });
        assert!(harness.has_text(words), "{job:?}");
        for key in [
            "processes-run",
            "processes-stop",
            "processes-spotlight",
            "processes-clean-up",
        ] {
            assert!(disabled(&harness, key), "{key} while {job:?}");
        }
    }
    harness.change(|app| {
        processes::update(app, WORKSPACE, processes::Msg::Run);
        processes::update(app, WORKSPACE, processes::Msg::Spotlight(true));
        processes::update(app, WORKSPACE, processes::Msg::CleanUp);
    });
    assert_eq!(
        asked(&harness, runs) + asked(&harness, spotlight_starts) + asked(&harness, clean_ups),
        0
    );
}
