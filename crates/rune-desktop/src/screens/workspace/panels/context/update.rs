use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::workspace_intel::ContextAttachment;
use rune::TextEdit;

use super::super::read;
use super::State;
use crate::daemon::DaemonError;
use crate::domain::context::{ContextKind, ContextSource};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::context as copy;
use crate::ui::AsyncAction;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;

#[derive(Debug, Clone)]
pub enum Msg {
    Load,
    /// Choose what the next entry is.
    Kind(ContextKind),
    /// Add what is typed.
    Add { pinned: bool },
    Added(Result<ContextAttachment, DaemonError>),
    /// Ask before removing: agents stop seeing it.
    AskRemove(i64),
    Remove(i64),
    Removed(Result<i64, DaemonError>),
}

fn state_mut<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut State> {
    let panels = app.screens.workspace.panels.of_mut(workspace)?;
    Some(&mut panels.context)
}

pub fn update(app: &mut AppState, workspace: &str, msg: Msg) {
    match msg {
        Msg::Load => read(
            app,
            workspace,
            ArchcarRequest::ListContextAttachments {
                workspace: workspace.to_owned(),
            },
            |panels| &mut panels.context.list,
            |response| {
                expect_response!(
                    response,
                    ArchcarResponse::ContextAttachments { attachments, .. } => attachments
                )
            },
        ),
        Msg::Kind(kind) => {
            if let Some(state) = state_mut(app, workspace) {
                state.kind = kind;
            }
        }
        Msg::Add { pinned } => add(app, workspace, pinned),
        Msg::Added(result) => {
            let done = result.map(|_| {
                if let Some(state) = state_mut(app, workspace) {
                    state.draft = TextEdit::new("");
                }
                copy::ADDED.to_owned()
            });
            finish(app, workspace, done, copy::not_added);
        }
        Msg::AskRemove(attachment) => ask_remove(app, workspace, attachment),
        Msg::Remove(attachment) => {
            let request = ArchcarRequest::RemoveContextAttachment {
                workspace: workspace.to_owned(),
                attachment_id: attachment,
            };
            act(app, workspace, true, request, |response| {
                Msg::Removed(response.and_then(|response| {
                    expect_response!(
                        response,
                        ArchcarResponse::ContextAttachmentRemoved { attachment_id } => attachment_id
                    )
                }))
            });
        }
        Msg::Removed(result) => {
            let done = result.map(|removed| {
                if let Some(list) = state_mut(app, workspace).and_then(|state| state.list.value_mut()) {
                    list.retain(|attachment| attachment.id != removed);
                }
                copy::REMOVED.to_owned()
            });
            finish(app, workspace, done, copy::not_removed);
        }
    }
}

fn act(
    app: &mut AppState,
    workspace: &str,
    removing: bool,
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
    state.removing = removing;
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        update(app, &workspace, answer(response));
    });
}

fn finish(
    app: &mut AppState,
    workspace: &str,
    result: Result<String, DaemonError>,
    failed: fn(&str) -> String,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    state.action = match result {
        Ok(message) => AsyncAction::Done(message),
        Err(DaemonError::Superseded) => AsyncAction::Idle,
        Err(error) => AsyncAction::Failed(failed(&error.to_string())),
    };
    update(app, workspace, Msg::Load);
}

fn add(app: &mut AppState, workspace: &str, pinned: bool) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    let body = state.draft.text.trim().to_owned();
    if body.is_empty() {
        return;
    }
    let request = ArchcarRequest::AddContextAttachment {
        workspace: workspace.to_owned(),
        source: ContextSource::LOCAL.to_owned(),
        kind: state.kind.wire().to_owned(),
        body_or_ref: body,
        scope: String::new(),
        pinned,
    };
    act(app, workspace, false, request, |response| {
        Msg::Added(response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::ContextAttachmentAdded { attachment } => attachment
            )
        }))
    });
}

fn ask_remove(app: &mut AppState, workspace: &str, attachment: i64) {
    let Some(body) = state_mut(app, workspace).and_then(|state| {
        let list = state.list.value()?;
        let found = list.iter().find(|have| have.id == attachment)?;
        Some(found.body_or_ref.clone())
    }) else {
        return;
    };
    let workspace = workspace.to_owned();
    let prompt = Prompt::confirm(
        copy::REMOVE_TITLE,
        &copy::remove_detail(&body),
        crate::strings::panels::REMOVE,
        move |app| update(app, &workspace, Msg::Remove(attachment)),
    )
    .destructive()
    .opener(&format!("context-{attachment}-remove"));
    overlay::ask(app, prompt);
}
