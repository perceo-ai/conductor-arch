//! The tab of a chat the timeline has not opened: it says whether the
//! agent is at work and how many messages wait, from the daemon's session
//! events and two small reads, without reading the conversation.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarInputKind, ArchcarRequest, ArchcarResponse, QueuedArchcarInput,
};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;

use super::super::{background, model};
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
        editing_until: None,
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
    // Every other session a test announces runs, and is parked.
    daemon.respond(|request| match request {
        ArchcarRequest::GetSessionStatus { session_id } if *session_id != SESSION => {
            Some(ArchcarResponse::SessionStatus {
                session_id: *session_id,
                status: "running".to_owned(),
                runtime_state: AgentSessionState::Running,
                ready: false,
                pending_interactions: 0,
                capabilities: None,
            })
        }
        _ => None,
    });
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

/// A chat the workspace has not listed when its session is announced.
const LATE: i64 = 12;

/// The session of chat `chat` in these tests.
const fn session_of(chat: i64) -> i64 {
    chat + 1_000
}

/// The daemon announces a running session for `chat`.
fn announce(harness: &mut Harness, chat: i64) {
    harness.emit(ArchcarEvent::SessionStarted {
        session_id: session_of(chat),
        thread_id: chat,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed: true,
        ready: false,
        runtime_state: Some(AgentSessionState::Running),
    });
}

fn exit(harness: &mut Harness, session_id: i64) {
    harness.emit(ArchcarEvent::SessionExited {
        session_id,
        exit_code: Some(0),
    });
}

fn remembered(harness: &Harness, chat: i64) -> bool {
    background::remembered(harness.state(), ChatId(chat))
}

/// A chat with no live session: closing it leaves nothing worth keeping.
const IDLE: i64 = 9;

#[test]
fn a_background_record_is_gone_once_its_idle_chat_closes() {
    let (mut harness, chats, _) = open_with_away(0);
    assert!(remembered(&harness, IDLE), "tracked once listed, tab or not");
    harness.click(&format!("chat-tab-close-{IDLE}"));
    assert_eq!(chats.open(), [TALKED, AWAY]);
    assert!(!remembered(&harness, IDLE), "nothing was worth keeping for it");
}

/// Finding 2 (P1): `CloseChatThread` only marks a chat closed; it does not
/// stop its agent. Forgetting a live session's facts when the chat closes
/// loses them for good, since the daemon will not announce that session
/// again once another client brings the chat back while this one shows
/// something else.
#[test]
fn closing_a_working_chat_keeps_its_state_for_when_it_is_seen_again() {
    let (mut harness, chats, _) = open_with_away(0);
    assert_eq!(facts(&harness).0, Generation::Generating, "AWAY starts working");
    harness.click(&format!("chat-tab-close-{AWAY}"));
    harness.click_role("button", copy::CLOSE_CONFIRM);
    assert_eq!(chats.open(), [TALKED, IDLE]);
    assert!(remembered(&harness, AWAY), "a live session is not gone with its tab");

    // Another client reopens it; this one's next listing sees it again,
    // still showing a different chat, and no new session event arrives --
    // the daemon already announced this one.
    chats.lock().push(thread(AWAY, "Flaky sync"));
    harness.dispatch(Msg::Resync);
    assert!(harness.has(&tab(AWAY)), "{:?}", harness.keys());
    assert_eq!(facts(&harness).0, Generation::Generating, "still shows working once it is back");
}

#[test]
fn a_background_record_is_gone_once_its_session_exits_with_no_tab() {
    let (mut harness, _, _) = open_with_away(0);
    announce(&mut harness, LATE);
    assert!(remembered(&harness, LATE), "noted before its chat is listed");
    exit(&mut harness, session_of(LATE));
    assert!(!remembered(&harness, LATE), "nothing is left to answer for it");
    assert!(remembered(&harness, AWAY), "another chat's record stays");
}

#[test]
fn a_session_announced_before_its_chat_is_listed_shows_once_it_is() {
    let (mut harness, chats, _) = open_with_away(0);
    announce(&mut harness, LATE);
    // Another listing comes first, as another workspace's would.
    harness.dispatch(Msg::Resync);
    assert!(remembered(&harness, LATE), "an earlier listing keeps it");

    chats.lock().push(thread(LATE, "Late chat"));
    harness.dispatch(Msg::Resync);
    assert!(harness.has(&tab(LATE)), "{:?}", harness.keys());
    let app = harness.state();
    assert_eq!(model::generation(app, ChatId(LATE)), Generation::Generating);
}

#[test]
fn a_session_exit_finds_its_chat_by_session() {
    let (mut harness, _, _) = open_with_away(0);
    let unlisted = [20, 21, 22, 23];
    for chat in unlisted {
        announce(&mut harness, chat);
    }
    let index = |harness: &Harness| background::session_index_len(harness.state());
    assert_eq!(index(&harness), unlisted.len() + 1, "and AWAY's");

    exit(&mut harness, session_of(21));
    assert_eq!(index(&harness), unlisted.len());
    assert!(!remembered(&harness, 21));
    for chat in [20, 22, 23, AWAY] {
        assert!(remembered(&harness, chat), "chat {chat} is untouched");
    }
    assert_eq!(facts(&harness), (Generation::Generating, 0));
}

/// Finding 1 (P1): an older `SessionExited` deletes the whole record even
/// when a replacement session has already taken it over, because the
/// removal only looked at whether the chat had a tab -- not at whether its
/// session was actually gone.
#[test]
fn an_older_exit_does_not_forget_the_session_that_replaced_it() {
    let (mut harness, _, _) = open_with_away(0);
    let old_session = session_of(LATE);
    announce(&mut harness, LATE);
    assert!(remembered(&harness, LATE), "noted before its chat is listed");

    // A replacement starts after the old session's snapshot became exited,
    // but before its exit event reaches this client.
    let new_session = old_session + 1;
    harness.emit(ArchcarEvent::SessionStarted {
        session_id: new_session,
        thread_id: LATE,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed: false,
        ready: false,
        runtime_state: Some(AgentSessionState::Running),
    });
    assert!(remembered(&harness, LATE));

    // The old session's exit, arriving late, must not drop the one that
    // replaced it: LATE still has no tab, so the old code dropped the
    // whole record here.
    exit(&mut harness, old_session);
    assert!(remembered(&harness, LATE), "the newer session's record survives");
    let app = harness.state();
    assert_eq!(
        model::generation(app, ChatId(LATE)),
        Generation::Generating,
        "the newer session is still live"
    );
}

/// Finding 3 (P2): a status read that finds a session gone -- as a missed
/// exit event would -- clears `background.session` but used to leave the
/// matching `by_session` entry behind forever, since nothing else could
/// ever find it to remove it.
#[test]
fn a_missed_exit_found_by_a_status_read_leaves_no_orphan_index_entry() {
    let (mut harness, chats, away) = open_with_away(0);
    assert_eq!(background::session_index_len(harness.state()), 1, "AWAY's session is indexed");

    // The daemon no longer knows AWAY's session: its exit was missed.
    away.set(None, 0);
    harness.dispatch(Msg::Resync);
    assert_eq!(
        background::session_index_len(harness.state()),
        0,
        "its index entry goes with it, not just its session field"
    );
    assert!(remembered(&harness, AWAY), "the chat itself is still tracked, now idle");

    // Closing it afterwards removes the now-empty record outright, with no
    // orphan left in the index.
    harness.click(&format!("chat-tab-close-{AWAY}"));
    assert_eq!(chats.open(), [TALKED, IDLE]);
    assert!(!remembered(&harness, AWAY), "nothing was left to keep");
    assert_eq!(background::session_index_len(harness.state()), 0);
}

/// Finding 4 (P2): checking that a record exists does not reject a reply
/// for an earlier record with the same chat id. A queue read in flight
/// when a chat closes can land after the chat is seen again under a fresh
/// record, and used to overwrite its count through `Resource::finish`.
#[test]
fn a_stale_queue_reply_does_not_overwrite_a_fresher_count() {
    let (mut harness, _, _) = open_with_away(0);

    // The first call this test's requests answer is the one released
    // first, regardless of which was asked for first: it stands in for
    // the fresh read, asked for after the chat is seen again. The second
    // stands in for the stale one, asked for before the chat closed.
    let calls = Arc::new(Mutex::new(0_u8));
    let counted = Arc::clone(&calls);
    harness.daemon.respond(move |request| match request {
        ArchcarRequest::ListQueuedChatInputs { thread_id } if *thread_id == IDLE => {
            let mut calls = counted.lock().unwrap_or_else(PoisonError::into_inner);
            *calls += 1;
            let level = if *calls == 1 { 5 } else { 1 };
            Some(ArchcarResponse::QueuedChatInputs {
                thread_id: IDLE,
                inputs: (1..=level).map(|n| queued_input_for(IDLE, n)).collect(),
            })
        }
        _ => None,
    });

    let daemon = harness.state().daemon.clone();
    daemon.park();
    // A read for IDLE goes out and is held back, as if the chat closed
    // while it was still in flight.
    harness.emit(ArchcarEvent::ChatQueueUpdated { thread_id: IDLE });
    harness.change(|app| background::forget(app, ChatId(IDLE)));
    assert!(!remembered(&harness, IDLE), "closed with no live session to keep");

    // IDLE is seen again: a fresh record, and a fresh read goes out too.
    harness.emit(ArchcarEvent::ChatQueueUpdated { thread_id: IDLE });

    assert!(daemon.release_newest(), "the fresh read answers first");
    harness.settle();
    assert_eq!(model::queued(harness.state(), ChatId(IDLE)), 5, "the fresh count lands");

    assert!(daemon.release_oldest(), "the stale read answers last");
    harness.settle();
    assert_eq!(
        model::queued(harness.state(), ChatId(IDLE)),
        5,
        "the stale reply must not overwrite the fresher record's count"
    );
}

/// Greptile on #506 (P2): closing a chat keeps its record for the live
/// session, so a status read in flight across the close can come back to
/// a record with no tab. Finding the session gone there used to leave the
/// record empty in the map for good: its index entry was gone with the
/// session, so no exit event could ever find it to remove it.
#[test]
fn a_status_read_that_finds_a_closed_chats_session_gone_drops_its_record() {
    let (mut harness, chats, away) = open_with_away(0);
    let daemon = harness.state().daemon.clone();
    daemon.park();
    // A status read for AWAY goes out and is held back.
    harness.emit(ArchcarEvent::TurnCompleted {
        session_id: SESSION,
        thread_id: AWAY,
        status: Some("completed".to_owned()),
        duration_ms: None,
    });

    // AWAY closes while that read is still in flight. The close was asked
    // for after the read, so answering newest first lands it first.
    harness.click(&format!("chat-tab-close-{AWAY}"));
    harness.click_role("button", copy::CLOSE_CONFIRM);
    while chats.open() != [TALKED, IDLE] {
        assert!(daemon.release_newest(), "the close is answered");
        harness.settle();
    }
    assert!(remembered(&harness, AWAY), "kept for the session still live");

    // Its exit is never seen; the held read finds the session gone.
    away.set(None, 0);
    while daemon.release_newest() {
        harness.settle();
    }
    assert_eq!(background::session_index_len(harness.state()), 0);
    assert!(
        !remembered(&harness, AWAY),
        "with no session and no tab, nothing is left to keep"
    );
}

fn queued_input_for(thread_id: i64, n: i64) -> QueuedArchcarInput {
    QueuedArchcarInput {
        id: n,
        thread_id,
        input: format!("Queued message {n}"),
        visible_input: None,
        kind: ArchcarInputKind::User,
        session_kind: SessionKind::new("claude"),
        created_at: "1766400000".to_owned(),
        updated_at: "1766400000".to_owned(),
        editing_until: None,
    }
}
