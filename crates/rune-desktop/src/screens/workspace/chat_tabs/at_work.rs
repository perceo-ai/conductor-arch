//! Which workspaces have an agent at work, for the sidebar's rows.
//!
//! The daemon's workspace list counts the agent sessions that are alive,
//! and a session stays alive, parked, long after its turn has ended. Alive
//! is not at work: a row that spun for every live session spun for every
//! chat that had ever been used. So what each announced session is doing
//! is kept here, for every workspace, open or not, from the daemon's
//! session events and a status read whenever one says a session may have
//! started or ended a turn.
//!
//! This is kept apart from the tabs' own record of the chats they have not
//! opened: that one answers for chats with a tab, and forgets the rest.

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::session_state::AgentSessionState;

use crate::daemon::DaemonError;
use crate::domain::chat::{Generation, SessionFacts, generation};
use crate::expect_response;
use crate::state::{AppState, Resource};

/// The wire value of a session's process status while it runs.
const RUNNING: &str = "running";

/// One live agent session, as last announced or read.
#[derive(Debug)]
struct Session {
    workspace: String,
    chat: i64,
    facts: SessionFacts,
    /// Reads of the session's status. The answer goes into `facts`.
    status: Resource<()>,
}

impl Session {
    const fn at_work(&self) -> bool {
        !matches!(generation(Some(&self.facts), false, false), Generation::Idle)
    }
}

/// Every live agent session the daemon has announced, by its id.
#[derive(Debug, Default)]
pub struct State {
    sessions: BTreeMap<i64, Session>,
}

const fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.chat_tabs.at_work
}

/// How many agents in `workspace` are producing output, or about to. A
/// parked agent, however alive, is not one of them.
fn agents_at_work(state: &State, workspace: &str) -> usize {
    let sessions = state.sessions.values();
    sessions
        .filter(|session| session.workspace == workspace && session.at_work())
        .count()
}

/// Tell the inventory what is known here. After the workspaces are read,
/// and whenever a session here changes.
pub fn sync(app: &mut AppState) {
    let state = &app.screens.workspace.chat_tabs.at_work;
    app.inventory
        .set_agents_at_work(|workspace| agents_at_work(state, workspace));
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::SessionStarted {
            session_id,
            thread_id,
            workspace,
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
            let session = Session {
                workspace: workspace.clone(),
                chat: *thread_id,
                facts: SessionFacts {
                    id: *session_id,
                    runtime: runtime_state.unwrap_or(parked),
                    ready: *ready,
                },
                status: Resource::default(),
            };
            state(app).sessions.insert(*session_id, session);
        }
        ArchcarEvent::SessionReady { session_id, .. } => {
            if let Some(session) = state(app).sessions.get_mut(session_id) {
                session.facts.runtime = AgentSessionState::WaitingForInput;
                session.facts.ready = true;
            }
        }
        ArchcarEvent::SessionExited { session_id, .. } => {
            state(app).sessions.remove(session_id);
        }
        // A turn ended, though a queued message may have opened the next.
        ArchcarEvent::TurnCompleted { thread_id, .. } => read_chat(app, *thread_id, false),
        // A parked session may have taken a message and gone to work: a
        // message sent to it is announced as one, and a queued one handed
        // to it only as a change to the queue. While it works, neither needs
        // a read: the turn's end is announced.
        ArchcarEvent::SessionMessagesUpdated { thread_id }
        | ArchcarEvent::ChatQueueUpdated { thread_id } => read_chat(app, *thread_id, true),
        ArchcarEvent::WorkspaceRenamed { old_name, new_name } => {
            for session in state(app).sessions.values_mut() {
                if session.workspace == *old_name {
                    new_name.clone_into(&mut session.workspace);
                }
            }
        }
        _ => return,
    }
    sync(app);
}

/// Events may have been missed: a session may have ended its turn, or
/// exited, unannounced. Every session here is read again.
pub fn on_resync(app: &mut AppState) {
    let sessions: Vec<i64> = state(app).sessions.keys().copied().collect();
    for session_id in sessions {
        read_status(app, session_id);
    }
}

/// Test-only: how many agents in `workspace` are at work, as known here.
#[cfg(test)]
#[must_use]
pub fn at_work_in(app: &AppState, workspace: &str) -> usize {
    agents_at_work(&app.screens.workspace.chat_tabs.at_work, workspace)
}

/// Read the status of the sessions of `chat`; with `parked_only`, of those
/// that are not known to be at work.
fn read_chat(app: &mut AppState, chat: i64, parked_only: bool) {
    let sessions: Vec<i64> = state(app)
        .sessions
        .iter()
        .filter(|(_, session)| session.chat == chat && !(parked_only && session.at_work()))
        .map(|(id, _)| *id)
        .collect();
    for session_id in sessions {
        read_status(app, session_id);
    }
}

fn read_status(app: &mut AppState, session_id: i64) {
    let Some(session) = state(app).sessions.get_mut(&session_id) else {
        return;
    };
    if !session.status.begin() {
        return;
    }
    let request = ArchcarRequest::GetSessionStatus { session_id };
    app.daemon.request(request, move |app, response| {
        let again = took(app, session_id, response);
        sync(app);
        if again {
            read_status(app, session_id);
        }
    });
}

/// Take the answer to a status read. Returns whether another is owed.
fn took(
    app: &mut AppState,
    session_id: i64,
    response: Result<ArchcarResponse, DaemonError>,
) -> bool {
    let status = response.and_then(|response| {
        expect_response!(response, ArchcarResponse::SessionStatus {
            status,
            runtime_state,
            ready,
            ..
        } => (status, runtime_state, ready))
    });
    let sessions = &mut state(app).sessions;
    // Exited while this read was in flight.
    let Some(session) = sessions.get_mut(&session_id) else {
        return false;
    };
    match status {
        Err(DaemonError::Superseded) => false,
        // An exit this client never saw.
        Ok((status, _, _)) if status != RUNNING => {
            sessions.remove(&session_id);
            false
        }
        Ok((_, runtime, ready)) => {
            session.facts.runtime = runtime;
            session.facts.ready = ready;
            session.status.finish(Ok(()))
        }
        // The daemon no longer knows the session. A daemon that did not
        // answer says nothing about it.
        Err(DaemonError::Refused(_)) => {
            sessions.remove(&session_id);
            false
        }
        Err(error) => session.status.finish(Err(error)),
    }
}
