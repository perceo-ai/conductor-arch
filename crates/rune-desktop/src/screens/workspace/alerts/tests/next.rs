//! The shortcut that goes to the next chat that needs the person.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::attention::{AttentionItem, AttentionKind, AttentionQueue};
use rune::{Key, Mods};

use super::{ELSEWHERE, FakeChat, chat, open, session_started, turn_completed};
use crate::screens::workspace::alerts;
use crate::state::Route;
use crate::strings::alerts as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::Msg as ShellMsg;

const KEYS: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn item(kind: AttentionKind, workspace: &str, thread_id: Option<i64>) -> AttentionItem {
    AttentionItem {
        kind,
        workspace: workspace.to_owned(),
        repository: "conductor".to_owned(),
        thread_id,
        session_id: None,
        headline: String::new(),
        detail: None,
        rank: 0,
    }
}

fn needs(daemon: &FakeDaemon, items: Vec<AttentionItem>) {
    daemon.respond(move |request| {
        matches!(request, ArchcarRequest::ListAttention {}).then(|| ArchcarResponse::Attention {
            queue: AttentionQueue {
                generated_at: String::new(),
                items: items.clone(),
            },
        })
    });
}

fn press(app: &mut Harness) {
    app.press(Key::Command('u'), KEYS);
    app.settle();
}

fn route(app: &Harness) -> Route {
    app.state().nav.current().clone()
}

fn workspace(name: &str) -> Route {
    Route::Workspace {
        name: name.to_owned(),
    }
}

fn toasts(app: &Harness) -> String {
    app.state().overlays.toasts.messages().join("|")
}

#[test]
fn an_agent_that_asked_comes_before_a_chat_that_finished_and_the_keys_go_round() {
    let chat = chat();
    let mut app = open(&chat);
    app.dispatch(ShellMsg::Navigate(Route::Settings));
    // Finished while nobody was looking at it.
    let elsewhere = FakeChat::conversation(fixtures::SECOND_WORKSPACE, ELSEWHERE, 1);
    elsewhere.serve(&app.daemon);
    app.emit(session_started(ELSEWHERE, fixtures::SECOND_WORKSPACE));
    app.emit(turn_completed(ELSEWHERE));
    app.settle();
    let asked = item(AttentionKind::AgentAsked, fixtures::FIRST_WORKSPACE, Some(super::THREAD));
    needs(&app.daemon, vec![asked]);

    press(&mut app);
    assert_eq!(route(&app), workspace(fixtures::FIRST_WORKSPACE));
    assert!(alerts::on_screen(app.state(), super::THREAD));
    press(&mut app);
    assert_eq!(route(&app), workspace(fixtures::SECOND_WORKSPACE));
    assert!(alerts::on_screen(app.state(), ELSEWHERE));
    // That one is read now; the question still waits.
    press(&mut app);
    assert_eq!(route(&app), workspace(fixtures::FIRST_WORKSPACE));
    press(&mut app);
    assert_eq!(route(&app), workspace(fixtures::FIRST_WORKSPACE));
    assert!(toasts(&app).contains(copy::NOTHING_WAITING));
}

#[test]
fn what_is_not_a_chat_in_trouble_is_passed_over() {
    let mut app = open(&chat());
    app.dispatch(ShellMsg::Navigate(Route::Settings));
    let first = fixtures::FIRST_WORKSPACE;
    needs(
        &app.daemon,
        vec![
            item(AttentionKind::PrOpen, first, None),
            item(AttentionKind::ChecksFailed, first, None),
            item(AttentionKind::Idle, first, Some(super::THREAD)),
        ],
    );
    press(&mut app);
    assert_eq!(route(&app), Route::Settings);
    assert_eq!(toasts(&app), copy::NOTHING_WAITING);
}

#[test]
fn a_service_that_does_not_answer_is_said() {
    let mut app = open(&chat());
    app.daemon.set_unreachable(Some("gone"));
    press(&mut app);
    assert!(toasts(&app).contains(copy::NEXT_FAILED));
}
