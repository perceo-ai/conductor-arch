//! A chat whose agent is signed out: the banner offers its sign-in, and the
//! tabs of stopped chats say so.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarInputKind, ArchcarRequest};
use archductor_core::session_kind::SessionKind;
use archductor_core::turn_stop::{ChatStop, TurnStopCause};

use super::desk::{Desk, OTHER_THREAD, SESSION, THREAD, five_hour_limit};
use super::{control, keys};
use crate::strings::composer as copy;
use crate::testing::{Harness, fixtures};
use crate::ui;

const SHELL: i64 = 77;

fn stop(thread_id: i64, cause: TurnStopCause) -> ChatStop {
    ChatStop {
        thread_id,
        cause,
        window: None,
        resets_at: None,
        holds_queue: false,
        can_continue: false,
        ..five_hour_limit(ui::now())
    }
}

fn failed(harness: &mut Harness) {
    harness.emit(ArchcarEvent::SessionError {
        session_id: Some(SESSION),
        thread_id: Some(THREAD),
        message: "Not logged in".to_owned(),
        usage_limit: false,
    });
    harness.settle();
}

#[test]
fn signing_in_runs_the_agents_own_command_in_a_terminal() {
    let desk = Desk::default();
    desk.set_limit(Some(stop(THREAD, TurnStopCause::SignIn)));
    let mut harness = desk.open();
    failed(&mut harness);
    assert!(harness.has_text(copy::SIGNED_OUT), "{:?}", harness.texts());
    harness.assert_accessible();
    assert!(harness.snapshot("composer-signed-out-dark").exists());

    harness.click(&control(keys::SIGN_IN));
    harness.emit(ArchcarEvent::SessionStarted {
        session_id: SHELL,
        thread_id: 0,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        kind: SessionKind::SHELL,
        pid: 1,
        ready: true,
        runtime_state: None,
        replayed: false,
    });
    harness.settle();
    let typed = |request| match request {
        ArchcarRequest::SendInput { session_id: SHELL, input, kind: ArchcarInputKind::RawTerminal, .. } => Some(input),
        _ => None,
    };
    let typed: Vec<String> = harness.daemon.requests().into_iter().filter_map(typed).collect();
    assert_eq!(typed, ["claude auth login\r"]);
}

#[test]
fn any_other_failure_offers_no_sign_in() {
    let desk = Desk::default();
    desk.set_limit(Some(stop(THREAD, TurnStopCause::Unclear)));
    let mut harness = desk.open();
    failed(&mut harness);
    assert!(harness.has(&control(keys::BANNER)));
    assert!(!harness.has(&control(keys::SIGN_IN)));
}

#[test]
fn the_tab_of_a_stopped_chat_says_why_until_it_goes_on() {
    let tab = |harness: &Harness, chat: i64| {
        let tree = harness.tree();
        tree.find(&format!("chat-tab-{chat}")).expect("a tab").name.clone().unwrap_or_default()
    };
    let desk = Desk::default();
    desk.set_other_stops(vec![stop(OTHER_THREAD, TurnStopCause::SignIn)]);
    desk.set_limit(Some(stop(THREAD, TurnStopCause::Unclear)));
    let mut harness = desk.open();
    assert_eq!(tab(&harness, OTHER_THREAD), "Second chat, signed out");
    assert_eq!(tab(&harness, THREAD), "Retry queue", "the chat on show says it itself");
    assert!(harness.has(&format!("chat-tab-mark-{OTHER_THREAD}")));

    // Accepted: it goes on by itself.
    let continuing = ChatStop { continuing: true, ..stop(OTHER_THREAD, TurnStopCause::UsageLimit) };
    for others in [vec![continuing], Vec::new()] {
        desk.set_other_stops(others);
        harness.emit(ArchcarEvent::ChatStopChanged { thread_id: OTHER_THREAD });
        harness.settle();
        assert_eq!(tab(&harness, OTHER_THREAD), "Second chat");
    }
}
