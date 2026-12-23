use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::workspace_intel::TaskUpdate;
use rune::TextEdit;

use super::super::{read, seams, todos};
use super::{Job, State};
use crate::daemon::DaemonError;
use crate::domain::context::{PERSON_SOURCE_REF, WORKSPACE_SCOPE, current_chat_section};
use crate::domain::work_items::TaskStatus;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::summary as copy;
use crate::ui::AsyncAction;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;

#[derive(Debug, Clone)]
pub enum Msg {
    Load,
    /// Ask the daemon to rewrite the summary from what has happened.
    Refresh,
    /// Whether the refresh changed anything.
    Refreshed(Result<bool, DaemonError>),
    /// Open the editor on the saved text, or close it and drop the edit.
    ToggleEditor,
    /// Ask the daemon for a draft to edit.
    Draft,
    Drafted(Result<String, DaemonError>),
    Save,
    Saved(Result<(), DaemonError>),
    /// The person chose a status for a task.
    SetStatus { task: i64, status: TaskStatus },
    /// Mark a task blocked, with the reason the person gave.
    Block { task: i64, reason: String },
    TaskSaved(Result<(), DaemonError>),
}

fn state_mut<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut State> {
    let panels = app.screens.workspace.panels.of_mut(workspace)?;
    Some(&mut panels.summary)
}

pub fn update(app: &mut AppState, workspace: &str, msg: Msg) {
    let name = || workspace.to_owned();
    match msg {
        Msg::Load => load(app, workspace),
        Msg::Refresh => act(
            app,
            workspace,
            Job::Refresh,
            ArchcarRequest::RefreshSummary {
                workspace: name(),
                scope_type: WORKSPACE_SCOPE.to_owned(),
                scope_id: None,
            },
            |response| {
                Msg::Refreshed(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::SummaryRefreshed { result, .. } => result.changed)
                }))
            },
        ),
        Msg::Refreshed(result) => {
            let done = result.map(|changed| if changed { copy::REFRESHED } else { copy::UP_TO_DATE });
            finish(app, workspace, done, copy::not_refreshed);
        }
        Msg::ToggleEditor => {
            if let Some(state) = state_mut(app, workspace) {
                state.editor = match state.editor {
                    Some(_) => None,
                    None => Some(TextEdit::new(saved_text(state))),
                };
                state.action = AsyncAction::Idle;
            }
        }
        Msg::Draft => act(
            app,
            workspace,
            Job::Draft,
            ArchcarRequest::DraftSummary {
                workspace: name(),
                session_id: None,
            },
            |response| {
                Msg::Drafted(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::SummaryDraft { body_markdown, .. } => body_markdown)
                }))
            },
        ),
        Msg::Drafted(result) => {
            let done = result.map(|draft| {
                if let Some(state) = state_mut(app, workspace) {
                    state.editor = Some(TextEdit::new(draft));
                }
                copy::DRAFT_READY
            });
            finish(app, workspace, done, copy::not_drafted);
        }
        Msg::Save => save(app, workspace),
        Msg::Saved(result) => {
            let done = result.map(|()| {
                if let Some(state) = state_mut(app, workspace) {
                    state.editor = None;
                }
                copy::SAVED
            });
            finish(app, workspace, done, copy::not_saved);
        }
        Msg::SetStatus { task, status } => set_status(app, workspace, task, &status),
        Msg::Block { task, reason } => {
            let update = TaskUpdate {
                status: Some(TaskStatus::Blocked.wire().to_owned()),
                blocked_reason: Some(Some(reason)),
                ..TaskUpdate::default()
            };
            save_task(app, workspace, task, update);
        }
        Msg::TaskSaved(result) => match result {
            Ok(()) => finish(app, workspace, Ok(""), copy::not_updated),
            Err(error) => finish(app, workspace, Err(error), copy::not_updated),
        },
    }
}

fn saved_text(state: &State) -> &str {
    match state.summary.value() {
        Some(Some(summary)) => &summary.body_markdown,
        _ => "",
    }
}

fn load(app: &mut AppState, workspace: &str) {
    let name = || workspace.to_owned();
    read(
        app,
        workspace,
        ArchcarRequest::ListSummaries { workspace: name() },
        |panels| &mut panels.summary.summary,
        |response| {
            expect_response!(response, ArchcarResponse::Summaries { summaries, .. } => {
                summaries.into_iter().find(|summary| summary.scope_type == WORKSPACE_SCOPE)
            })
        },
    );
    read(
        app,
        workspace,
        ArchcarRequest::ListTasks { workspace: name() },
        |panels| &mut panels.summary.tasks,
        |response| expect_response!(response, ArchcarResponse::Tasks { tasks, .. } => tasks),
    );
    read(
        app,
        workspace,
        ArchcarRequest::ListSessionOverlaps { workspace: name() },
        |panels| &mut panels.summary.overlaps,
        |response| expect_response!(response, ArchcarResponse::SessionOverlaps { overlaps, .. } => overlaps),
    );
    // The open work lists todos too; they are the Todos panel's to read.
    todos::update(app, workspace, todos::Msg::Load);
    let chat = seams::current_chat(app, workspace);
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    state.chat_id = chat;
    // A read still out is for the chat on show before; its answer is not
    // taken, whether or not a new one goes out.
    state.chat_read = state.chat_read.wrapping_add(1);
    let Some(chat) = chat else {
        return;
    };
    let ticket = state.chat_read;
    state.chat.begin();
    let request = ArchcarRequest::GetContextBriefing {
        workspace: name(),
        thread_id: Some(chat.0),
    };
    let workspace = name();
    app.daemon.request(request, move |app, response| {
        let Some(state) = state_mut(app, &workspace) else {
            return;
        };
        if state.chat_read != ticket {
            return;
        }
        state.chat.settle(response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ContextBriefing { briefing } => {
                current_chat_section(&briefing.body_markdown)
            })
        }));
    });
}

/// Send a request that changes something, once: a second press while the
/// first is running does nothing.
fn act(
    app: &mut AppState,
    workspace: &str,
    job: Job,
    request: ArchcarRequest,
    answer: fn(Result<ArchcarResponse, DaemonError>) -> Msg,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    if state.action.is_busy() {
        return;
    }
    state.action = AsyncAction::Busy;
    state.job = job;
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        update(app, &workspace, answer(response));
    });
}

/// Say how an action went (nothing, for an empty message), then read again.
fn finish(
    app: &mut AppState,
    workspace: &str,
    result: Result<&str, DaemonError>,
    failed: fn(&str) -> String,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    state.action = match result {
        Ok("") | Err(DaemonError::Superseded) => AsyncAction::Idle,
        Ok(message) => AsyncAction::Done(message.to_owned()),
        Err(error) => AsyncAction::Failed(failed(&error.to_string())),
    };
    load(app, workspace);
}

fn save(app: &mut AppState, workspace: &str) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    let Some(editor) = &state.editor else {
        return;
    };
    let body = editor.text.trim().to_owned();
    if body.is_empty() {
        if !state.action.is_busy() {
            state.action = AsyncAction::Failed(copy::NOTHING_TO_SAVE.to_owned());
        }
        return;
    }
    let request = ArchcarRequest::SaveSummary {
        workspace: workspace.to_owned(),
        scope_type: WORKSPACE_SCOPE.to_owned(),
        scope_id: None,
        body_markdown: body,
        // Marks the text as a person's, so the daemon's own refresh leaves
        // it alone.
        source_refs: vec![PERSON_SOURCE_REF.to_owned()],
    };
    act(app, workspace, Job::Save, request, |response| {
        Msg::Saved(response.and_then(|response| {
            expect_response!(response, ArchcarResponse::SummarySaved { .. } => ())
        }))
    });
}

fn set_status(app: &mut AppState, workspace: &str, task: i64, status: &TaskStatus) {
    let Some((title, current, reason)) = state_mut(app, workspace).and_then(|state| {
        let found = state.tasks.value()?.iter().find(|have| have.id == task)?;
        let reason = found.blocked_reason.as_deref().map(str::trim).unwrap_or_default();
        Some((found.title.clone(), TaskStatus::parse(&found.status), !reason.is_empty()))
    }) else {
        return;
    };
    if current == *status {
        return;
    }
    // The daemon refuses a blocked task with no reason, so ask for one.
    if *status == TaskStatus::Blocked && !reason {
        let workspace = workspace.to_owned();
        let prompt = Prompt::input(
            copy::BLOCKED_TITLE,
            copy::BLOCKED_REASON,
            "",
            copy::BLOCKED_CONFIRM,
            move |app, reason| update(app, &workspace, Msg::Block { task, reason }),
        )
        .message(&title)
        .opener(&format!("task-{task}-status"));
        overlay::ask(app, prompt);
        return;
    }
    let update = TaskUpdate {
        status: Some(status.wire().to_owned()),
        // Leaving "blocked" clears why it was.
        blocked_reason: (*status != TaskStatus::Blocked && reason).then_some(None),
        ..TaskUpdate::default()
    };
    save_task(app, workspace, task, update);
}

fn save_task(app: &mut AppState, workspace: &str, task: i64, update: TaskUpdate) {
    let request = ArchcarRequest::UpdateTask {
        workspace: workspace.to_owned(),
        task_id: task,
        update,
    };
    act(app, workspace, Job::Task, request, |response| {
        Msg::TaskSaved(response.and_then(|response| {
            expect_response!(response, ArchcarResponse::TaskSaved { .. } => ())
        }))
    });
}
