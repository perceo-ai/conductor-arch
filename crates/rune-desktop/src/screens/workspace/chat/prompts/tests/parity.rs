//! The parity sweep (WP-30A): prompt behavior in PARITY.md §1.4 that the
//! package's own tests did not drive. Each test names the row it proves in
//! `docs/rune/WP-30-CHECKLIST.md`.

use archductor_core::archcar::harness_contract::{
    ProviderInteractionKind, ProviderInteractionResolution,
};
use archductor_core::session_state::AgentSessionState;

use super::super::super::keys;
use super::super::super::tests::{THREAD, open};
use super::{WORKSPACE, asked, chat, permission};
use crate::testing::chat::interaction;

/// Interactions: a question that offers nothing to choose from is answered
/// the way a permission is.
#[test]
fn a_question_with_no_choices_is_allowed_or_denied() {
    let record = interaction(
        "ask-1",
        WORKSPACE,
        THREAD,
        ProviderInteractionKind::UserQuestion,
        "May I go on?",
        "",
    );
    let (chat, mut harness) = asked(record);
    assert!(harness.has(&format!("chat-prompt-{THREAD}-allow")), "{:?}", harness.keys());
    harness.assert_accessible();
    harness.click(&format!("chat-prompt-{THREAD}-deny"));
    assert_eq!(
        chat.answers(),
        [("ask-1".to_owned(), ProviderInteractionResolution::Deny { reason: None })]
    );
}

/// Interactions: "allow for session" is its own answer, not "allow".
#[test]
fn allowing_for_the_session_says_so_to_the_daemon() {
    let (chat, mut harness) = asked(permission("ask-1"));
    harness.click(&format!("chat-prompt-{THREAD}-allow-session"));
    assert_eq!(
        chat.answers(),
        [("ask-1".to_owned(), ProviderInteractionResolution::ApproveForSession)]
    );
}

/// Interactions, "Effects on state": while the agent waits for an answer
/// the chat is not generating. The loader goes, the composer says who is
/// waiting, and there is no turn to stop.
#[test]
fn a_chat_waiting_for_an_answer_is_not_generating() {
    let chat = chat();
    chat.set_session(Some((AgentSessionState::Running, false)));
    let mut harness = open(&chat);
    assert!(harness.has("chat-loader"), "{:?}", harness.keys());
    assert!(harness.has(&format!("composer-stop-{THREAD}")));

    harness.emit(chat.ask(permission("ask-1")));
    harness.advance(0.3);
    assert!(harness.has(&keys::prompt(THREAD)));
    assert!(!harness.has("chat-loader"), "waiting on the reader is not generating");
    assert!(harness.has(&format!("composer-waiting-{THREAD}")), "{:?}", harness.keys());
    assert!(!harness.has(&format!("composer-stop-{THREAD}")));
}
