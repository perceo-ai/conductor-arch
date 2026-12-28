//! A turn that failed, and an agent waiting to try its API again.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarProjectionItem};
use archductor_core::session_state::AgentSessionState;

use super::{THREAD, conversation, keys, open};
use crate::strings::chat_cards as card_copy;
use crate::strings::composer as composer_copy;
use crate::testing::chat::{FakeChat, item};
use crate::testing::Harness;

const SESSION: i64 = THREAD + 1_000;
const WHY: &str = "API Error: 529 the service is overloaded";

/// The two events the daemon sends when a turn fails and the agent lives.
fn fail(harness: &mut Harness) {
    harness.emit(ArchcarEvent::SessionError {
        session_id: Some(SESSION),
        thread_id: Some(THREAD),
        message: WHY.to_owned(),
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
