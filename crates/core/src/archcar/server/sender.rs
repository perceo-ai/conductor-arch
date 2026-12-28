//! Says on a request's message who sent it, before anything acts on it.

use std::sync::{Arc, Mutex};

use tracing::warn;

use super::{is_managed, load_or_restore_session_handle, RequestSender, ServerState};
use crate::archcar::protocol::{
    ArchcarInputDelivery, ArchcarInputKind, ArchcarRequest, RequestEnvelope,
};
use crate::message_sender::{chat_of_token, is_slash_command, split, Sender};
use crate::workspace::WorkspaceStore;

impl RequestSender {
    /// Who sends `envelope`. A token makes it an agent, whatever else it says.
    pub(super) fn of(envelope: &RequestEnvelope, state: &Arc<Mutex<ServerState>>) -> Self {
        let chat = envelope.sender_token.as_deref().and_then(|token| {
            let db_path = state.lock().unwrap().db_path.clone();
            chat_of_token(&db_path, token).unwrap_or_else(|err| {
                warn!(error = %format!("{err:#}"), "could not check who sends a request");
                None
            })
        });
        Self {
            archductor_id: envelope.archductor_id,
            from_agent: envelope.from_agent
                || envelope.archductor_id.is_some()
                || envelope.sender_token.is_some(),
            chat,
            unattended: envelope.unattended,
        }
    }

    fn identity(self, state: &Arc<Mutex<ServerState>>) -> Sender {
        if let Some(chat) = self.chat {
            let db_path = state.lock().unwrap().db_path.clone();
            return WorkspaceStore::open_app(&db_path)
                .and_then(|store| store.sender_of_chat(chat))
                .unwrap_or(Sender::UnknownAgent);
        }
        if self.from_agent {
            Sender::UnknownAgent
        } else if self.unattended {
            Sender::Unknown
        } else {
            Sender::Person
        }
    }
}

/// `request` with the line that says who sent it on every message in it.
/// A terminal gets none: its shell would run the line.
pub(super) fn mark_request(
    sender: RequestSender,
    mut request: ArchcarRequest,
    state: &Arc<Mutex<ServerState>>,
) -> ArchcarRequest {
    match &mut request {
        ArchcarRequest::SendInput {
            session_id,
            input,
            visible_input,
            kind,
            delivery,
        } => {
            let handle = load_or_restore_session_handle(state, *session_id)
                .ok()
                .flatten()
                .filter(is_managed);
            if let Some(handle) = handle {
                let sender = sender.identity(state);
                if sender == Sender::Person && *delivery == ArchcarInputDelivery::Immediate {
                    let thread_id = handle.snapshot.lock().unwrap().thread_id;
                    if let Some(queued) = queued_with_a_line(state, thread_id, input) {
                        let written = std::mem::replace(input, queued);
                        visible_input.get_or_insert(written);
                        return request;
                    }
                }
                mark_input(sender, input, visible_input, kind);
            }
        }
        ArchcarRequest::QueueChatInput {
            input,
            visible_input,
            kind,
            from_agent,
            ..
        } => {
            let sender = RequestSender {
                from_agent: sender.from_agent || *from_agent,
                ..sender
            };
            mark_input(sender.identity(state), input, visible_input, kind);
        }
        ArchcarRequest::SaveQueuedChatInput {
            input,
            visible_input,
            ..
        } => mark_input(
            sender.identity(state),
            input,
            visible_input,
            &ArchcarInputKind::User,
        ),
        // These keep the line on the text alone. Whoever queues the message
        // takes it off what the person sees.
        ArchcarRequest::StartWorkspace {
            first_message: Some(message),
            ..
        } => mark_text(&sender.identity(state), &mut message.text),
        ArchcarRequest::ReplyToDecision { reply, .. } => {
            if let Some(text) = reply.text_mut() {
                mark_text(&sender.identity(state), text);
            }
        }
        ArchcarRequest::StartBackgroundTask { input } => {
            let sender = sender.identity(state);
            mark_text(&sender, &mut input.prompt);
            for prompt in input
                .extra_agents
                .iter_mut()
                .filter_map(|agent| agent.prompt.as_mut())
            {
                mark_text(&sender, prompt);
            }
        }
        _ => {}
    }
    request
}

/// The waiting message that says `text`, with the line on it. An app that
/// sends a waiting message at once sends what it was shown, which is without
/// the line, and takes the message off the queue afterwards. It is still from
/// whoever sent it first.
fn queued_with_a_line(
    state: &Arc<Mutex<ServerState>>,
    thread_id: i64,
    text: &str,
) -> Option<String> {
    let db_path = state.lock().unwrap().db_path.clone();
    let waiting = WorkspaceStore::open_app(&db_path)
        .and_then(|store| store.list_queued_chat_inputs(thread_id))
        .unwrap_or_else(|err| {
            warn!(error = %format!("{err:#}"), "could not check who sent a waiting message");
            Vec::new()
        });
    waiting
        .into_iter()
        .map(|queued| queued.input)
        .find(|input| matches!(split(input), (Some(_), body) if body == text))
}

fn mark_input(
    sender: Sender,
    input: &mut String,
    visible_input: &mut Option<String>,
    kind: &ArchcarInputKind,
) {
    let sender = match (sender, kind) {
        (_, ArchcarInputKind::RawTerminal | ArchcarInputKind::WatchUpdate) => return,
        (Sender::Person, ArchcarInputKind::ReviewPrompt) => Sender::Automatic,
        // The person pressed a button, and Archductor wrote what it asks.
        (Sender::Person, ArchcarInputKind::ControlCommand)
            if !is_slash_command(input)
                && visible_input.as_ref().is_some_and(|shown| shown != input) =>
        {
            Sender::Automatic
        }
        (sender, _) => sender,
    };
    if sender == Sender::Person || input.trim().is_empty() {
        return;
    }
    // A command that moves a chat writes to it itself, and says so. That
    // tells more than "unknown", and is not the person either.
    if sender == Sender::Unknown && split(input).0 == Sender::Automatic.line().as_deref() {
        return;
    }
    let marked = sender.mark(input);
    let written = std::mem::replace(input, marked);
    visible_input.get_or_insert(written);
}

/// A blank text stays blank, so that it is still refused.
fn mark_text(sender: &Sender, text: &mut String) {
    if !text.trim().is_empty() {
        *text = sender.mark(text);
    }
}
