//! Which workspaces have an agent at work: kept from the daemon's session
//! events, and a status read whenever one may have started or ended a turn,
//! or events may have been missed.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;

use super::super::at_work;
use super::{TALKED, open, sent, thread};
use crate::testing::{Harness, fixtures};
use crate::update::Msg;

/// Where the agents here work: a workspace the app has not opened, so no
/// tab of it reads their status, and what is read here is this tracker's.
const WORKSPACE: &str = fixtures::SECOND_WORKSPACE;
/// The chat whose agent is busy when the app connects.
const BUSY: i64 = 20;
/// The chat whose agent is parked when the app connects.
const PARKED: i64 = 21;

const fn session_of(chat: i64) -> i64 {
    chat + 1_000
}

/// A session's runtime state and whether it is parked.
type Status = (AgentSessionState, bool);

/// What the daemon says of each session's status. A session missing here
/// is one the daemon no longer knows.
#[derive(Clone, Default)]
struct Statuses {
    inner: Arc<Mutex<BTreeMap<i64, Status>>>,
}

impl Statuses {
    fn set(&self, chat: i64, status: Option<Status>) {
        let mut statuses = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        match status {
            Some(status) => statuses.insert(session_of(chat), status),
            None => statuses.remove(&session_of(chat)),
        };
    }

    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let ArchcarRequest::GetSessionStatus { session_id } = request else {
            return None;
        };
        let statuses = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        Some(statuses.get(session_id).map_or_else(
            || ArchcarResponse::Error {
                message: format!("unknown session {session_id}"),
            },
            |(runtime_state, ready)| ArchcarResponse::SessionStatus {
                session_id: *session_id,
                status: "running".to_owned(),
                runtime_state: *runtime_state,
                ready: *ready,
                pending_interactions: 0,
                capabilities: None,
            },
        ))
    }
}

/// The first workspace open, and [`WORKSPACE`] with an agent mid-turn in
/// [`BUSY`] and one waiting in [`PARKED`], as the daemon replays them to a
/// client that connects.
fn open_with_agents() -> (Harness, Statuses) {
    let (mut harness, _) = open(vec![thread(TALKED, "Retry queue")]);
    let statuses = Statuses::default();
    statuses.set(BUSY, Some((AgentSessionState::Running, false)));
    statuses.set(PARKED, Some((AgentSessionState::WaitingForInput, true)));
    let served = statuses.clone();
    harness.daemon.respond(move |request| served.answer(request));
    harness.emit(replayed(BUSY, AgentSessionState::Running, false));
    harness.emit(replayed(PARKED, AgentSessionState::WaitingForInput, true));
    (harness, statuses)
}

fn replayed(chat: i64, runtime_state: AgentSessionState, ready: bool) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: session_of(chat),
        thread_id: chat,
        workspace: WORKSPACE.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed: true,
        ready,
        runtime_state: Some(runtime_state),
    }
}

fn at_work(harness: &Harness) -> usize {
    at_work::at_work_in(harness.state(), WORKSPACE)
}

fn status_reads(harness: &Harness) -> usize {
    sent(harness, |request| matches!(request, ArchcarRequest::GetSessionStatus { .. }))
}

#[test]
fn a_resync_drops_a_busy_session_that_exited_unannounced() {
    let (mut harness, statuses) = open_with_agents();
    assert_eq!(at_work(&harness), 1, "the busy agent, not the parked one");

    // While events were missed, the busy session exited. The reconnect
    // replays only the parked one, and nothing announces the exit.
    statuses.set(BUSY, None);
    harness.dispatch(Msg::Resync);
    harness.emit(replayed(PARKED, AgentSessionState::WaitingForInput, true));
    assert_eq!(at_work(&harness), 0, "no agent is at work");

    // The parked session is still known, and goes to work when it takes a
    // message.
    statuses.set(PARKED, Some((AgentSessionState::Running, false)));
    harness.emit(ArchcarEvent::SessionMessagesUpdated { thread_id: PARKED });
    assert_eq!(at_work(&harness), 1);
}

#[test]
fn a_queued_message_handed_to_a_parked_session_puts_it_to_work() {
    let (mut harness, statuses) = open_with_agents();
    harness.emit(ArchcarEvent::SessionExited {
        session_id: session_of(BUSY),
        exit_code: Some(0),
    });
    assert_eq!(at_work(&harness), 0);

    // The daemon marks the session busy, hands it the queued message, and
    // says only that the queue changed.
    statuses.set(PARKED, Some((AgentSessionState::Running, false)));
    harness.emit(ArchcarEvent::ChatQueueUpdated { thread_id: PARKED });
    assert_eq!(at_work(&harness), 1);

    // Once it is known at work, the queue changing under it asks nothing:
    // the turn's end is announced, and a queue change cannot end it.
    let before = status_reads(&harness);
    for _ in 0..3 {
        harness.emit(ArchcarEvent::ChatQueueUpdated { thread_id: PARKED });
    }
    assert_eq!(status_reads(&harness), before);
    assert_eq!(at_work(&harness), 1);
}
