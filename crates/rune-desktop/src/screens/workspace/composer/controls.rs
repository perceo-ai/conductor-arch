//! How a chat is told to run: its model, effort, fast mode, plan mode and
//! whether it asks before each tool.
//!
//! Model, effort and fast mode belong to the agent session. A chat with no
//! session yet has nothing to tell, so the choice is kept as *owed* and
//! sent when a session starts. Plan and ask mode belong to the chat, and
//! the daemon keeps them with or without a session.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use super::model;
use super::seams;
use super::state::{Choices, Problem};
use super::update::report;
use crate::daemon::DaemonError;
use crate::domain::ChatId;
use crate::domain::chat::{Approval, Effort};
use crate::screens::workspace::chat;
use crate::screens::workspace::chats;
use crate::state::AppState;
use crate::strings::composer as copy;

pub fn set_model(app: &mut AppState, thread_id: i64, agent: SessionKind, model: Option<String>) {
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    if agent != target.agent {
        // Another agent cannot take over a chat: it gets one of its own.
        seams::open_chat_with(app, &target, agent, model);
        return;
    }
    let Some(model) = model else {
        return;
    };
    choose(app, thread_id, Choices { model: Some(model), ..Choices::default() });
}

pub fn set_effort(app: &mut AppState, thread_id: i64, effort: Effort) {
    choose(app, thread_id, Choices { effort: Some(effort), ..Choices::default() });
}

pub fn toggle_fast(app: &mut AppState, thread_id: i64) {
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    choose(app, thread_id, Choices { fast: Some(!target.fast), ..Choices::default() });
}

/// Take a choice: tell the session if there is one, otherwise owe it.
fn choose(app: &mut AppState, thread_id: i64, choice: Choices) {
    let session = model::target(app, thread_id).and_then(|target| target.session);
    match session {
        Some(session) => tell(app, thread_id, session.id, choice),
        None => {
            let owed = &mut app.screens.workspace.composer.chat_mut(thread_id).owed;
            merge(owed, choice);
        }
    }
}

fn merge(into: &mut Choices, from: Choices) {
    into.model = from.model.or_else(|| into.model.take());
    into.effort = from.effort.or(into.effort);
    into.fast = from.fast.or(into.fast);
}

/// A session started for chat `thread_id`: tell it what was chosen while
/// there was none.
pub fn session_started(app: &mut AppState, thread_id: i64, session_id: i64) {
    let composer = &mut app.screens.workspace.composer;
    let Some(state) = composer.chats.get_mut(&thread_id) else {
        return;
    };
    let owed = std::mem::take(&mut state.owed);
    if !owed.is_empty() {
        tell(app, thread_id, session_id, owed);
    }
}

/// Tell session `session_id` each part of `choice`. What the daemon accepts
/// is shown as the chat's own; what it refuses is dropped, with a notice.
fn tell(app: &mut AppState, thread_id: i64, session_id: i64, choice: Choices) {
    app.daemon.run(
        move |transport| {
            let mut accepted = Choices::default();
            let mut refused = None;
            if let Some(model) = choice.model {
                let request = ArchcarRequest::SetSessionModel {
                    session_id,
                    model: Some(model.clone()),
                };
                match transport.send(request) {
                    Ok(_) => accepted.model = Some(model),
                    Err(error) => refused = Some(error),
                }
            }
            if let Some(effort) = choice.effort {
                let request = ArchcarRequest::SetSessionEffort {
                    session_id,
                    effort: Some(effort.wire().to_owned()),
                };
                match transport.send(request) {
                    Ok(_) => accepted.effort = Some(effort),
                    Err(error) => refused = Some(error),
                }
            }
            if let Some(fast_mode) = choice.fast {
                let request = ArchcarRequest::SetSessionFastMode { session_id, fast_mode };
                match transport.send(request) {
                    Ok(_) => accepted.fast = Some(fast_mode),
                    Err(error) => refused = Some(error),
                }
            }
            Ok((accepted, refused))
        },
        move |app, outcome| match outcome {
            Ok((accepted, refused)) => {
                chats::changed(app, ChatId(thread_id), |summary| {
                    if let Some(model) = &accepted.model {
                        summary.model = Some(model.clone());
                    }
                    summary.effort = accepted.effort.or(summary.effort);
                    summary.fast = accepted.fast.unwrap_or(summary.fast);
                });
                report(app, copy::CHOICE_FAILED, refused);
            }
            Err(error) => report(app, copy::CHOICE_FAILED, Some(error)),
        },
    );
}

pub fn toggle_plan(app: &mut AppState, thread_id: i64) {
    let chats = &app.screens.workspace.chat;
    let planning = chats.chat(thread_id).is_some_and(|chat| chat.plan.planning);
    let request = ArchcarRequest::SetChatPlanMode {
        thread_id,
        plan_mode: !planning,
    };
    app.daemon.request(request, move |app, response| changed(app, thread_id, response));
}

pub fn toggle_ask(app: &mut AppState, thread_id: i64) {
    let chats = &app.screens.workspace.chat;
    let asking = chats.chat(thread_id).is_some_and(|chat| chat.approval == Approval::Ask);
    let next = if asking { Approval::Unattended } else { Approval::Ask };
    let Some(mode) = next.wire() else {
        return;
    };
    let request = ArchcarRequest::SetChatApprovalMode {
        thread_id,
        mode: mode.to_owned(),
    };
    app.daemon.request(request, move |app, response| changed(app, thread_id, response));
}

/// The daemon answered a change to the chat: read the chat to show what it
/// now says, or say why nothing changed.
fn changed(app: &mut AppState, thread_id: i64, response: Result<ArchcarResponse, DaemonError>) {
    match response {
        Ok(_) => chat::update(app, chat::Msg::Refresh { thread_id }),
        Err(DaemonError::Superseded) => {}
        Err(error) => {
            let state = app.screens.workspace.composer.chat_mut(thread_id);
            state.problem = Some(Problem::Change(error.to_string()));
        }
    }
}
