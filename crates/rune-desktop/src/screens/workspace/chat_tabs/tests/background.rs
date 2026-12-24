//! The tab of a chat the timeline has not opened: it says whether the
//! agent is at work and how many messages wait, from the daemon's session
//! events and two small reads, without reading the conversation.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarInputKind, ArchcarRequest, ArchcarResponse, QueuedArchcarInput,
};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;

use super::super::model;
use super::{Chats, TALKED, daemon, sent, shown, tab, thread};
use crate::domain::ChatId;
use crate::domain::chat::Generation;
use crate::state::Route;
use crate::strings::chat_tabs as copy;
use crate::testing::{Harness, fixtures};
use crate::update::Msg;

/// The chat in the background.
const AWAY: i64 = 8;
const SESSION: i64 = AWAY + 1_000;

/// A session's runtime state and whether it is parked.
type Status = (AgentSessionState, bool);

/// What the daemon says of [`AWAY`]: its session's status, `None` once the
/// daemon no longer knows the session, and how many messages wait.
#[derive(Clone)]
struct Away {
    inner: Arc<Mutex<(Option<Status>, i64)>>,
}

impl Away {
    fn set(&self, session: Option<Status>, queued: i64) {
        *self.inner.lock().unwrap_or_else(PoisonError::into_inner) = (session, queued);
    }

    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let (session, queued) = *self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        match request {
            ArchcarRequest::ListQueuedChatInputs { thread_id } if *thread_id == AWAY => {
                Some(ArchcarResponse::QueuedChatInputs {
                    thread_id: AWAY,
                    inputs: (1..=queued).map(queued_input).collect(),
                })
            }
            ArchcarRequest::GetSessionStatus { session_id } if *session_id == SESSION => {
                Some(session.map_or_else(
                    || ArchcarResponse::Error {
                        message: format!("unknown session {SESSION}"),
                    },
                    |(runtime_state, ready)| ArchcarResponse::SessionStatus {
                        session_id: SESSION,
                        status: "running".to_owned(),
                        runtime_state,
                        ready,
                        pending_interactions: 0,
                        capabilities: None,
                    },
                ))
            }
            _ => None,
        }
    }
}

fn queued_input(n: i64) -> QueuedArchcarInput {
    QueuedArchcarInput {
        id: n,
        thread_id: AWAY,
        input: format!("Queued message {n}"),
        visible_input: None,
        kind: ArchcarInputKind::User,
        session_kind: SessionKind::new("claude"),
        created_at: "1766400000".to_owned(),
        updated_at: "1766400000".to_owned(),
    }
}

/// A workspace with three chats, the first on show, and [`AWAY`] already
/// at work with `queued` messages waiting when the app connects.
fn open_with_away(queued: i64) -> (Harness, Chats, Away) {
    let threads = vec![
        thread(TALKED, "Retry queue"),
        thread(AWAY, "Flaky sync"),
        thread(9, "Rename worker"),
    ];
    let (daemon, chats) = daemon(threads);
    let away = Away {
        inner: Arc::new(Mutex::new((Some((AgentSessionState::Running, false)), queued))),
    };
    let served = away.clone();
    daemon.respond(move |request| served.answer(request));
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace { name })
        .start();
    // What the daemon tells every client that connects about each live
    // session.
    harness.emit(started(true, Some(AgentSessionState::Running)));
    (harness, chats, away)
}

fn started(replayed: bool, runtime_state: Option<AgentSessionState>) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: SESSION,
        thread_id: AWAY,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed,
        ready: false,
        runtime_state,
    }
}

fn facts(harness: &Harness) -> (Generation, usize) {
    let app = harness.state();
    (model::generation(app, ChatId(AWAY)), model::queued(app, ChatId(AWAY)))
}

/// Reads of the conversation by the timeline. The alerts' probe of a turn
/// that ends unseen asks for one row, and is not counted.
fn full_reads(harness: &Harness) -> usize {
    sent(harness, |request| {
        matches!(
            request,
            ArchcarRequest::GetChatProjection { thread_id, limit } if *thread_id == AWAY && *limit != Some(1)
        )
    })
}

#[test]
fn a_chat_working_behind_another_says_so_on_its_tab() {
    let (harness, _, _) = open_with_away(2);
    assert_eq!(shown(&harness), Some(TALKED), "the other chat is on show");
    assert!(
        harness.state().screens.workspace.chat.chat(AWAY).is_none(),
        "the timeline has not opened it"
    );
    assert_eq!(facts(&harness), (Generation::Generating, 2));
    let tree = harness.tree();
    let name = tree.find(&tab(AWAY)).and_then(|node| node.name.clone());
    assert_eq!(name.as_deref(), Some("Flaky sync, working, 2 queued"));
    assert_eq!(full_reads(&harness), 0, "the conversation is not read");
}

#[test]
fn closing_a_chat_working_behind_another_asks_first() {
    let (mut harness, chats, _) = open_with_away(0);
    harness.click(&format!("chat-tab-close-{AWAY}"));
    assert_eq!(chats.open(), [TALKED, AWAY, 9], "nothing closes until the answer");
    assert!(harness.has_text(copy::CLOSE_WORKING_TITLE), "{:?}", harness.texts());
    harness.click_role("button", copy::CLOSE_CONFIRM);
    assert_eq!(chats.open(), [TALKED, 9]);
}

#[test]
fn a_turn_starting_and_ending_behind_another_chat_shows_on_its_tab() {
    let (mut harness, _, away) = open_with_away(0);
    away.set(Some((AgentSessionState::WaitingForInput, true)), 0);
    harness.emit(ArchcarEvent::TurnCompleted {
        session_id: SESSION,
        thread_id: AWAY,
        status: Some("completed".to_owned()),
        duration_ms: None,
    });
    assert_eq!(facts(&harness), (Generation::Idle, 0));

    // Someone sends from another surface: the parked session goes to work,
    // and only the new message is announced.
    away.set(Some((AgentSessionState::Streaming, false)), 0);
    harness.emit(ArchcarEvent::SessionMessagesUpdated { thread_id: AWAY });
    assert_eq!(facts(&harness), (Generation::Generating, 0));

    // A message queued behind the turn.
    away.set(Some((AgentSessionState::Streaming, false)), 1);
    harness.emit(ArchcarEvent::ChatQueueUpdated { thread_id: AWAY });
    assert_eq!(facts(&harness), (Generation::Generating, 1));

    // While the turn streams, its messages ask nothing of the daemon.
    let statuses = |harness: &Harness| {
        sent(harness, |request| matches!(request, ArchcarRequest::GetSessionStatus { .. }))
    };
    let before = statuses(&harness);
    for _ in 0..5 {
        harness.emit(ArchcarEvent::SessionMessagesUpdated { thread_id: AWAY });
    }
    assert_eq!(statuses(&harness), before);
    assert_eq!(full_reads(&harness), 0, "the conversation is not read");
}

#[test]
fn a_resync_brings_a_background_tab_up_to_date() {
    let (mut harness, _, away) = open_with_away(2);
    assert_eq!(facts(&harness), (Generation::Generating, 2));

    // While events were missed, the turn ended and the queue drained.
    away.set(Some((AgentSessionState::WaitingForInput, true)), 0);
    harness.dispatch(Msg::Resync);
    assert_eq!(facts(&harness), (Generation::Idle, 0));

    // A session the daemon no longer knows has gone with whatever it was
    // doing.
    away.set(Some((AgentSessionState::Running, false)), 0);
    harness.emit(started(true, Some(AgentSessionState::Running)));
    assert_eq!(facts(&harness).0, Generation::Generating);
    away.set(None, 0);
    harness.dispatch(Msg::Resync);
    assert_eq!(facts(&harness), (Generation::Idle, 0));
}

#[test]
fn a_session_that_exits_behind_another_chat_leaves_its_tab_idle() {
    let (mut harness, _, _) = open_with_away(0);
    harness.emit(ArchcarEvent::SessionExited {
        session_id: SESSION,
        exit_code: Some(0),
    });
    assert_eq!(facts(&harness).0, Generation::Idle);
}
