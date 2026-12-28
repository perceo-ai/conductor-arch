//! What a tab knows of a chat the timeline has not opened: whether its
//! agent is at work, and how many messages wait.
//!
//! The timeline reads a chat only once it is shown, and one of its reads
//! costs five requests that grow with the chat. A tab needs two facts, so a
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
use crate::screens::workspace::chat::waiting;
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
    /// Set when this record is created, including one made afresh for a
    /// chat forgotten and brought back under the same id. A reply still on
    /// its way for the record this replaced carries the generation it
    /// answers for, so it is dropped instead of landing on this one.
    generation: u64,
}

/// Every chat the timeline has not opened that something is known of.
#[derive(Debug, Default)]
pub struct State {
    chats: BTreeMap<ChatId, Background>,
    /// Which chat an announced session belongs to, so `SessionExited` can
    /// find it without scanning every background record.
    by_session: BTreeMap<i64, ChatId>,
    /// The generation handed to the next record created fresh.
    next_generation: u64,
}

const fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.chat_tabs.background
}

fn known(app: &AppState, chat: ChatId) -> Option<&Background> {
    app.screens.workspace.chat_tabs.background.chats.get(&chat)
}

/// `chat`'s record, created fresh if nothing here knows of it yet. A record
/// made afresh gets a generation newer than any reply still on its way for
/// the one it replaced.
fn record(app: &mut AppState, chat: ChatId) -> &mut Background {
    let state = state(app);
    let next_generation = &mut state.next_generation;
    state.chats.entry(chat).or_insert_with(|| {
        *next_generation += 1;
        Background {
            generation: *next_generation,
            ..Background::default()
        }
    })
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
            record(app, chat).session = Some(SessionFacts {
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
            record(app, chat).session = Some(SessionFacts {
                id: *session_id,
                runtime: AgentSessionState::WaitingForInput,
                ready: true,
            });
            state(app).by_session.insert(*session_id, chat);
        }
        // A chat announced a second session before the first exited still
        // indexes the first; its exit finds a newer session and leaves it,
        // in the index and in the record, even with no tab to answer for.
        ArchcarEvent::SessionExited { session_id, .. } => {
            let Some(chat) = state(app).by_session.remove(session_id) else {
                return;
            };
            let Some(background) = state(app).chats.get_mut(&chat) else {
                return;
            };
            if background.session.is_some_and(|session| session.id == *session_id) {
                background.session = None;
            }
            let empty = background.session.is_none();
            // With its session gone and no tab, nothing is left to answer.
            if empty && !has_tab(app, chat) {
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
    if !wanted(app, chat) {
        return;
    }
    let background = record(app, chat);
    if !background.queue.begin() {
        return;
    }
    let generation = background.generation;
    let request = ArchcarRequest::ListQueuedChatInputs { thread_id: chat.0 };
    app.daemon.request(request, move |app, response| {
        let queued = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::QueuedChatInputs { inputs, .. } => waiting(&inputs).count())
        });
        // A chat forgotten meanwhile, or forgotten and brought back under
        // the same id, must not take an answer that was not meant for it.
        let Some(background) = state(app).chats.get_mut(&chat) else {
            return;
        };
        if background.generation != generation {
            return;
        }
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
    let background = record(app, chat);
    if !background.status.begin() {
        return;
    }
    let generation = background.generation;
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
        let background_state = state(app);
        // A chat forgotten meanwhile, or forgotten and brought back under
        // the same id, must not take an answer that was not meant for it.
        let Some(background) = background_state.chats.get_mut(&chat) else {
            return;
        };
        if background.generation != generation {
            return;
        }
        // Only the session that was asked about: another may have been
        // announced meanwhile.
        let asked = background.session.filter(|known| known.id == session.id);
        // Set when this read found the session gone, as a missed exit
        // event would: like that exit, it may leave nothing worth keeping.
        let mut gone = false;
        let again = match status {
            Err(DaemonError::Superseded) => false,
            Ok((status, runtime, ready)) => {
                if asked.is_some() {
                    let still_running = status == RUNNING;
                    background.session = still_running.then_some(SessionFacts {
                        id: session.id,
                        runtime,
                        ready,
                    });
                    // The status read found it gone, as a missed exit event
                    // would: the index must not outlive it.
                    if !still_running {
                        background_state.by_session.remove(&session.id);
                        gone = true;
                    }
                }
                background.status.finish(Ok(()))
            }
            Err(error) => {
                // The daemon no longer knows the session: an exit this
                // client never saw. A daemon that did not answer says
                // nothing about it.
                if asked.is_some() && matches!(error, DaemonError::Refused(_)) {
                    background.session = None;
                    background_state.by_session.remove(&session.id);
                    gone = true;
                }
                background.status.finish(Err(error))
            }
        };
        // A chat closed while this read was in flight kept its record for
        // the live session; with that session gone and no tab, nothing is
        // left to answer, and no exit event will come to clear it.
        if gone && !has_tab(app, chat) {
            state(app).chats.remove(&chat);
            return;
        }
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

/// Remove `chat`'s record once there is nothing in it worth keeping. A
/// live session is not gone just because its chat closes: `CloseChatThread`
/// does not stop the agent, and the daemon will not announce that session
/// again, so forgetting it here would cost the tab its working state were
/// the chat to come back (reopened, or simply listed again once another
/// client brings it back). It waits for the session itself to exit, or for
/// a status read to find it gone. A session already known gone is cleared
/// from the index with the record, so nothing there outlives it either.
pub fn forget(app: &mut AppState, chat: ChatId) {
    if state(app)
        .chats
        .get(&chat)
        .is_some_and(|background| background.session.is_some())
    {
        return;
    }
    if let Some(background) = state(app).chats.remove(&chat)
        && let Some(session) = background.session
    {
        state(app).by_session.remove(&session.id);
    }
}
