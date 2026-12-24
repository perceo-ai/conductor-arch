//! What a tab knows of a chat the timeline has not opened: whether its
//! agent is at work, and how many messages wait.
//!
//! The timeline reads a chat only once it is shown, and one of its reads
//! costs four requests that grow with the chat. A tab needs two facts, so a
//! chat it has not opened is kept current from the daemon's session events
//! and two small reads: the chat's queue, and the status of a session the
//! daemon has announced. Both are read whenever the workspace's chats are
//! listed, which every resync does, and again when an event says they moved.
//! A chat the timeline holds answers for itself.

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::session_state::AgentSessionState;

use super::model;
use crate::daemon::DaemonError;
use crate::domain::chat::{Generation, SessionFacts, generation as of};
use crate::domain::{ChatId, WorkspaceId};
use crate::expect_response;
use crate::state::{AppState, Resource};

/// The wire value of a session's process status while it runs.
const RUNNING: &str = "running";

/// One chat the timeline has not opened.
#[derive(Debug, Default)]
pub struct Background {
    /// The live session, as last announced or read.
    session: Option<SessionFacts>,
    /// Reads of the session's status. The answer goes into `session`.
    status: Resource<()>,
    /// How many messages wait.
    queue: Resource<usize>,
}

/// Every chat the timeline has not opened that something is known of.
#[derive(Debug, Default)]
pub struct State {
    chats: BTreeMap<ChatId, Background>,
    /// Which chat an announced session belongs to, so `SessionExited` can
    /// find it without scanning every background record.
    by_session: BTreeMap<i64, ChatId>,
}

const fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.chat_tabs.background
}

fn known(app: &AppState, chat: ChatId) -> Option<&Background> {
    app.screens.workspace.chat_tabs.background.chats.get(&chat)
}

/// Test-only: whether anything is still remembered for `chat`.
#[cfg(test)]
pub fn remembered(app: &AppState, chat: ChatId) -> bool {
    known(app, chat).is_some()
}

/// What the agent of `chat` is doing, as far as its tab can tell.
#[must_use]
pub fn generation(app: &AppState, chat: ChatId) -> Generation {
    let blocked = app.screens.workspace.chat_tabs.asked.contains(&chat);
    let session = known(app, chat).and_then(|chat| chat.session.as_ref());
    of(session, false, blocked)
}

/// How many messages wait in `chat`'s queue, as last read.
#[must_use]
pub fn queued(app: &AppState, chat: ChatId) -> usize {
    known(app, chat)
        .and_then(|chat| chat.queue.value().copied())
        .unwrap_or_default()
}

/// The timeline holds `chat`, so its tab reads what the timeline knows.
fn held(app: &AppState, chat: ChatId) -> bool {
    app.screens.workspace.chat.chat(chat.0).is_some()
}

/// Whether `chat` has a tab in some pane.
fn has_tab(app: &AppState, chat: ChatId) -> bool {
    let mut listed = app.screens.workspace.chats.values();
    listed.any(|chats| chats.threads.iter().any(|thread| thread.id == chat))
}

/// Whether anything here is worth reading for `chat`.
fn wanted(app: &AppState, chat: ChatId) -> bool {
    !held(app, chat) && has_tab(app, chat)
}

/// A workspace's chats were just listed: read what each tab the timeline
/// has not opened shows.
pub fn on_listed(app: &mut AppState, workspace: WorkspaceId) {
    let chats: Vec<ChatId> = model::open_chats(app, workspace)
        .iter()
        .map(|chat| chat.id)
        .collect();
    for chat in chats {
        read_queue(app, chat);
        read_status(app, chat);
    }
}

/// The daemon announced something. Sessions are noted for every chat,
/// tab or not: the daemon tells a client that just connected about every
/// live one, likely before any workspace's chats are listed.
pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::SessionStarted {
            session_id,
            thread_id,
            kind,
            ready,
            runtime_state,
            ..
        } if !kind.is_shell() => {
            let parked = if *ready {
                AgentSessionState::WaitingForInput
            } else {
                AgentSessionState::Starting
            };
            let chat = ChatId(*thread_id);
            state(app).chats.entry(chat).or_default().session = Some(SessionFacts {
                id: *session_id,
                runtime: runtime_state.unwrap_or(parked),
                ready: *ready,
            });
            state(app).by_session.insert(*session_id, chat);
        }
        ArchcarEvent::SessionReady {
            session_id,
            thread_id,
        } => {
            let chat = ChatId(*thread_id);
            state(app).chats.entry(chat).or_default().session = Some(SessionFacts {
                id: *session_id,
                runtime: AgentSessionState::WaitingForInput,
                ready: true,
            });
            state(app).by_session.insert(*session_id, chat);
        }
        // A chat announced a second session before the first exited still
        // indexes the first; its exit finds a newer session and leaves it.
        ArchcarEvent::SessionExited { session_id, .. } => {
            let Some(chat) = state(app).by_session.remove(session_id) else {
                return;
            };
            if let Some(background) = state(app).chats.get_mut(&chat)
                && background.session.is_some_and(|session| session.id == *session_id)
            {
                background.session = None;
            }
            // With its session gone and no tab, nothing is left to answer.
            if !has_tab(app, chat) {
                state(app).chats.remove(&chat);
            }
        }
        // A turn ended, though a queued message may have opened the next.
        ArchcarEvent::TurnCompleted { thread_id, .. } => read_status(app, ChatId(*thread_id)),
        // Nothing else says a parked session took a message and went to
        // work. While it works, the stream of these needs no read: the
        // turn's end is announced.
        ArchcarEvent::SessionMessagesUpdated { thread_id } => {
            let chat = ChatId(*thread_id);
            let parked = known(app, chat)
                .and_then(|chat| chat.session.as_ref())
                .is_some_and(|session| of(Some(session), false, false) == Generation::Idle);
            if parked {
                read_status(app, chat);
            }
        }
        ArchcarEvent::ChatQueueUpdated { thread_id } => {
            let chat = ChatId(*thread_id);
            read_queue(app, chat);
            read_status(app, chat);
        }
        _ => {}
    }
}

fn read_queue(app: &mut AppState, chat: ChatId) {
    if !wanted(app, chat) || !state(app).chats.entry(chat).or_default().queue.begin() {
        return;
    }
    let request = ArchcarRequest::ListQueuedChatInputs { thread_id: chat.0 };
    app.daemon.request(request, move |app, response| {
        let queued = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::QueuedChatInputs { inputs, .. } => inputs.len())
        });
        // A chat forgotten meanwhile stays forgotten.
        let Some(background) = state(app).chats.get_mut(&chat) else {
            return;
        };
        if background.queue.finish(queued) {
            read_queue(app, chat);
        }
    });
}

/// Read the status of the session announced for `chat`. A chat with none
/// announced has none: a session that starts says so.
fn read_status(app: &mut AppState, chat: ChatId) {
    if !wanted(app, chat) {
        return;
    }
    let Some(session) = known(app, chat).and_then(|chat| chat.session) else {
        return;
    };
    if !state(app).chats.entry(chat).or_default().status.begin() {
        return;
    }
    let request = ArchcarRequest::GetSessionStatus {
        session_id: session.id,
    };
    app.daemon.request(request, move |app, response| {
        let status = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::SessionStatus {
                status,
                runtime_state,
                ready,
                ..
            } => (status, runtime_state, ready))
        });
        let Some(background) = state(app).chats.get_mut(&chat) else {
            return;
        };
        // Only the session that was asked about: another may have been
        // announced meanwhile.
        let asked = background.session.filter(|known| known.id == session.id);
        let again = match status {
            Err(DaemonError::Superseded) => false,
            Ok((status, runtime, ready)) => {
                if asked.is_some() {
                    background.session = (status == RUNNING).then_some(SessionFacts {
                        id: session.id,
                        runtime,
                        ready,
                    });
                }
                background.status.finish(Ok(()))
            }
            Err(error) => {
                // The daemon no longer knows the session. A daemon that did
                // not answer says nothing about it.
                if asked.is_some() && matches!(error, DaemonError::Refused(_)) {
                    background.session = None;
                }
                background.status.finish(Err(error))
            }
        };
        if again {
            read_status(app, chat);
        }
    });
}

/// Test-only: how many announced sessions are indexed by id.
#[cfg(test)]
pub fn session_index_len(app: &AppState) -> usize {
    app.screens.workspace.chat_tabs.background.by_session.len()
}

/// Remove `chat`'s record entirely: once the chat itself is gone there is
/// nothing left here worth keeping, and nothing will read it again under
/// this id.
pub fn forget(app: &mut AppState, chat: ChatId) {
    if let Some(background) = state(app).chats.remove(&chat)
        && let Some(session) = background.session
    {
        state(app).by_session.remove(&session.id);
    }
}
