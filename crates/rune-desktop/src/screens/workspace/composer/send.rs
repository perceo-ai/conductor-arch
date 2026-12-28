//! Sending: the one path every message takes, whichever key or button
//! asked for it.

use archductor_core::archcar::harness_contract::ProviderInteractionResolution;
use archductor_core::archcar::protocol::{
    ArchcarInputDelivery, ArchcarInputKind, ArchcarRequest, ArchcarResponse,
};

use super::document::Document;
use super::edit;
use super::model::{self, Target};
use super::recall;
use super::state::Problem;
use crate::daemon::DaemonError;
use crate::screens::workspace::chat::{self, Phase};
use crate::state::AppState;

/// When a message should reach the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// When the agent is free. The daemon holds it until then, and starts
    /// the agent if it is not running.
    Queue,
    /// Now, into the turn that is running.
    Now,
}

/// What a message turned into on its way out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Queued,
    /// Into the live session: it shows in the timeline at once.
    Direct,
    /// As what to change in the plan that is waiting.
    PlanRevision,
}

/// Send what is in the input of chat `thread_id`. Nothing happens when it
/// is blank. A queued message being edited is saved instead, whichever way it
/// was asked for. The input empties at once; if the daemon refuses the message
/// it comes back, with the reason in the banner.
pub fn send(app: &mut AppState, thread_id: i64, delivery: Delivery) {
    if app.screens.workspace.composer.editing(thread_id).is_some() {
        edit::save(app, thread_id);
        return;
    }
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    let key = model::draft_key(app, thread_id);
    let document = app.screens.workspace.composer.draft(&key).document();
    if document.is_blank() {
        return;
    }
    let (route, request) = request(app, &target, delivery, document.for_agent(), document.for_reader());
    let composer = &mut app.screens.workspace.composer;
    let ticket = composer.take_draft(&key);
    composer.chat_mut(thread_id).problem = None;
    // The daemon starts the agent for a queued message: say so until it is up.
    let launching = route == Route::Queued && target.session.is_none();
    if launching {
        set_phase(app, thread_id, Phase::Launching);
    } else if model::session_failure(app, thread_id).is_some() {
        set_phase(app, thread_id, Phase::Ready);
    }
    app.daemon.request(request, move |app, response| {
        sent(app, thread_id, ticket, route, launching, document, response);
    });
}

fn request(
    app: &AppState,
    target: &Target,
    delivery: Delivery,
    input: String,
    visible: String,
) -> (Route, ArchcarRequest) {
    if let Some(interaction_id) = model::pending_plan(app, target.thread_id) {
        let resolution = ProviderInteractionResolution::Deny {
            reason: Some(input.trim().to_owned()),
        };
        let request = ArchcarRequest::ResolveProviderInteraction {
            interaction_id,
            resolution,
        };
        return (Route::PlanRevision, request);
    }
    match (delivery, target.session) {
        (Delivery::Now, Some(session)) => (
            Route::Direct,
            ArchcarRequest::SendInput {
                session_id: session.id,
                input,
                visible_input: Some(visible),
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Immediate,
            },
        ),
        _ => (
            Route::Queued,
            ArchcarRequest::QueueChatInput {
                thread_id: target.thread_id,
                input,
                visible_input: Some(visible),
                kind: ArchcarInputKind::User,
                session_kind: target.agent,
                verbatim: false,
                from_agent: false,
            },
        ),
    }
}

fn sent(
    app: &mut AppState,
    thread_id: i64,
    ticket: u64,
    route: Route,
    launching: bool,
    document: Document,
    response: Result<ArchcarResponse, DaemonError>,
) {
    let composer = &mut app.screens.workspace.composer;
    match response {
        Ok(_) => {
            composer.delivered(ticket);
            composer.prune();
            if route == Route::Direct {
                let text = document.for_reader();
                chat::update(app, chat::Msg::Sent { thread_id, text });
            }
            recall::remember(app, thread_id, document);
            chat::update(app, chat::Msg::Refresh { thread_id });
        }
        Err(error) => {
            composer.unsent(ticket);
            // An answer from a machine the app has left says nothing about
            // the message: it is back in its input, and that is all.
            if error == DaemonError::Superseded {
                return;
            }
            composer.chat_mut(thread_id).problem = Some(Problem::Send(error.to_string()));
            let chats = &app.screens.workspace.chat;
            let still_launching = chats.chat(thread_id).is_some_and(|chat| chat.phase == Phase::Launching);
            if launching && still_launching {
                set_phase(app, thread_id, Phase::Ready);
            }
        }
    }
}

pub(super) fn set_phase(app: &mut AppState, thread_id: i64, phase: Phase) {
    chat::update(app, chat::Msg::Phase { thread_id, phase });
}
