//! A turn that failed, and an agent waiting to try its API again.

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarProjectionItem, ORIGIN_ARCHDUCTOR_WATCH,
};
use archductor_core::session_state::AgentSessionState;

use super::{THREAD, conversation, keys, open};
use crate::screens::workspace::chat::pull;
use crate::screens::workspace::chat::state::{Chat, Phase};
use crate::strings::chat_cards as card_copy;
use crate::strings::composer as composer_copy;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{FakeDaemon, Harness};

const SESSION: i64 = THREAD + 1_000;
const WHY: &str = "API Error: 529 the service is overloaded";

/// The two events the daemon sends when a turn fails and the agent lives.
fn fail(harness: &mut Harness) {
    harness.emit(ArchcarEvent::SessionError {
        session_id: Some(SESSION),
        thread_id: Some(THREAD),
        message: WHY.to_owned(),
        usage_limit: false,
    });
    harness.emit(ArchcarEvent::SessionReady { session_id: SESSION, thread_id: THREAD });
}

fn live(chat: &FakeChat) {
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
}

#[test]
fn a_failure_stays_through_reads_and_goes_with_a_message_from_anywhere() {
    let chat = conversation(2);
    live(&chat);
    let mut harness = open(&chat);
    fail(&mut harness);
    harness.emit(chat.updated());
    assert!(harness.has_text(composer_copy::TURN_FAILED), "{:?}", harness.texts());
    assert!(harness.has_text(WHY));
    harness.assert_accessible();
    harness.snapshot("chat-turn-failed");

    // Sent from the phone, or the next one in the queue: this window only
    // sees it arrive.
    chat.user("Try once more.");
    harness.emit(chat.updated());
    harness.advance(1.0);
    assert!(!harness.has_text(composer_copy::TURN_FAILED), "{:?}", harness.texts());
}

fn failed(harness: &Harness) -> bool {
    harness.has_text(composer_copy::TURN_FAILED)
}

/// What the daemon stores when a turn fails.
fn push_failed_turn(chat: &FakeChat) {
    chat.push_item(ArchcarProjectionItem {
        title: "Turn result".to_owned(),
        status: "failed".to_owned(),
        ..item(&format!("failed-{}", chat.len()), "status_card", WHY)
    });
}

/// The queue sends its next message as soon as the agent is ready, which is
/// at once, so the first read after the failure already has it.
#[test]
fn a_queued_message_already_sent_at_the_first_read_takes_the_failure_down() {
    let chat = conversation(1);
    chat.user("This one fails.");
    live(&chat);
    let mut harness = open(&chat);
    push_failed_turn(&chat);
    chat.user("Next in the queue.");
    fail(&mut harness);
    harness.advance(1.0);
    assert!(!failed(&harness), "{:?}", harness.texts());
}

/// An agent that is not signed in fails before this window has read the
/// message it failed on. That message is not a new one.
#[test]
fn a_failure_quicker_than_the_first_read_of_its_message_stays() {
    let chat = conversation(1);
    live(&chat);
    let mut harness = open(&chat);
    chat.user("Fails at once.");
    push_failed_turn(&chat);
    fail(&mut harness);
    harness.emit(chat.updated());
    harness.advance(1.0);
    assert!(failed(&harness), "{:?}", harness.texts());
    chat.user("Again.");
    harness.emit(chat.updated());
    harness.advance(1.0);
    assert!(!failed(&harness), "{:?}", harness.texts());
}

/// Codex refused to start a message this window had not read. The daemon
/// keeps the refusal after the message, so the message is not a newer one.
#[test]
fn a_refusal_of_a_message_not_read_yet_stays() {
    let chat = conversation(1);
    live(&chat);
    let mut harness = open(&chat);
    chat.user("Refused.");
    chat.push_item(ArchcarProjectionItem {
        title: "Message refused".to_owned(),
        status: "failed".to_owned(),
        ..item("refused-1", "status_card", WHY)
    });
    fail(&mut harness);
    harness.advance(1.0);
    harness.emit(chat.updated());
    harness.advance(1.0);
    assert!(failed(&harness), "{:?}", harness.texts());
}

/// The result of the failed turn can land after the next message. An answer
/// to that message shows that the failure was not its own.
#[test]
fn a_late_result_goes_once_the_next_message_is_answered() {
    let chat = conversation(1);
    chat.user("This one fails.");
    live(&chat);
    let mut harness = open(&chat);
    chat.user("Next in the queue.");
    push_failed_turn(&chat);
    fail(&mut harness);
    harness.advance(1.0);
    assert!(failed(&harness), "{:?}", harness.texts());
    chat.agent("Done.");
    harness.emit(chat.updated());
    harness.advance(1.0);
    assert!(!failed(&harness), "{:?}", harness.texts());
}

/// A chat that is being read for the first time when `chat` fails, without
/// the daemon keeping a row for it.
fn failed_during_the_first_read(chat: &FakeChat) -> (Chat, FakeDaemon) {
    let daemon = chat.daemon();
    let mut opened = Chat::new(THREAD);
    opened.sync.flush();
    let _ = opened.sync.poll(0.0);
    assert!(opened.sync.in_flight());
    opened.fail(WHY.to_owned());
    read(&mut opened, &daemon);
    (opened, daemon)
}

fn read(chat: &mut Chat, daemon: &FakeDaemon) {
    chat.apply(pull::read(daemon, THREAD, 50).expect("the chat is read"));
    chat.sync.finished();
}

#[test]
fn a_failure_during_the_first_read_stays_until_the_next_message() {
    let chat = conversation(1);
    chat.user("Fails while the chat opens.");
    let (mut opened, daemon) = failed_during_the_first_read(&chat);
    read(&mut opened, &daemon);
    assert_eq!(opened.phase, Phase::Failed(WHY.to_owned()));
    chat.user("Again.");
    read(&mut opened, &daemon);
    assert_eq!(opened.phase, Phase::Ready);
}

#[test]
fn a_first_read_that_ends_with_a_newer_message_does_not_keep_the_failure() {
    let chat = conversation(1);
    chat.user("Fails while the chat opens.");
    push_failed_turn(&chat);
    chat.user("Next in the queue.");
    let (mut opened, daemon) = failed_during_the_first_read(&chat);
    read(&mut opened, &daemon);
    assert_eq!(opened.phase, Phase::Ready);
}

/// A new chat fails before anyone has said anything. The first message, from
/// the phone, is newer than that.
#[test]
fn the_first_message_of_an_empty_chat_takes_the_failure_down() {
    let chat = conversation(0);
    let (mut opened, daemon) = failed_during_the_first_read(&chat);
    assert_eq!(opened.phase, Phase::Failed(WHY.to_owned()));
    chat.user("Hello.");
    read(&mut opened, &daemon);
    assert_eq!(opened.phase, Phase::Ready);
}

/// The first message of a new chat, sent from here, fails before a read has
/// it. When it arrives it is still the message that failed.
#[test]
fn a_failure_of_the_first_message_sent_from_here_stays() {
    let chat = conversation(0);
    let daemon = chat.daemon();
    let mut opened = Chat::new(THREAD);
    opened.sync.flush();
    let _ = opened.sync.poll(0.0);
    opened.add_pending("Hello.");
    opened.fail(WHY.to_owned());
    read(&mut opened, &daemon);
    chat.user("Hello.");
    read(&mut opened, &daemon);
    read(&mut opened, &daemon);
    assert_eq!(opened.phase, Phase::Failed(WHY.to_owned()));
}

/// The daemon marks a watch update; its words can change.
#[test]
fn a_marked_watch_update_is_nobodys_message() {
    let chat = conversation(1);
    let (mut opened, daemon) = failed_during_the_first_read(&chat);
    chat.push_item(ArchcarProjectionItem {
        origin: Some(ORIGIN_ARCHDUCTOR_WATCH.to_owned()),
        ..item("watch-1", "user_chat", "docs-site finished")
    });
    read(&mut opened, &daemon);
    assert_eq!(opened.phase, Phase::Failed(WHY.to_owned()));
}

#[test]
fn a_watch_update_does_not_take_the_failure_down() {
    let chat = conversation(1);
    live(&chat);
    let mut harness = open(&chat);
    fail(&mut harness);
    chat.user("[Archductor watch] 1 change\n- docs-site · chat (#4) finished");
    harness.emit(chat.updated());
    harness.advance(1.0);
    assert!(failed(&harness), "{:?}", harness.texts());
}

#[test]
fn a_retry_notice_reads_as_waiting_and_not_as_an_error() {
    let chat = conversation(1);
    chat.user("And the runbook?");
    chat.push_item(ArchcarProjectionItem {
        title: "API retry".to_owned(),
        status: "running".to_owned(),
        ..item("retry-1", "retry_card", "overloaded")
    });
    chat.set_session(Some((AgentSessionState::Running, false)));
    let mut harness = open(&chat);
    assert!(harness.has(&keys::row("retry-1")), "{:?}", harness.keys());
    let retrying = card_copy::verb(crate::domain::chat::card::Verb::Retrying);
    assert!(harness.has_text(retrying), "{:?}", harness.texts());
    harness.assert_accessible();
    harness.snapshot("chat-retrying");
}
