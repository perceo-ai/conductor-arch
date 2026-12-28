//! A notification says whose chat it is about, and a click on it opens that
//! chat, whatever the app was doing.

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};

use super::{ArchcarEvent, ELSEWHERE, FakeChat, THREAD, asks, chat, notices, open, turn_completed};
use crate::daemon::DaemonId;
use crate::os::alerts::Clicked;
use crate::screens::workspace::alerts;
use crate::state::{AppState, Route};
use crate::strings::alerts as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::Msg as ShellMsg;

const HOME: &str = archductor_core::archductors::HOME_WORKSPACE;
const NAMED: &str = "Archductor \u{b7} Release watch";

/// The chat of the fixtures' first Archductor.
fn archductor_chat() -> i64 {
    let inventory = fixtures::inventory();
    let mut all = inventory.archductors.iter();
    all.find(|one| one.id == fixtures::FIRST_ARCHDUCTOR)
        .map(|one| one.thread_id)
        .unwrap()
}

fn failed(thread_id: i64) -> ArchcarEvent {
    ArchcarEvent::SessionError {
        session_id: Some(thread_id + 1_000),
        thread_id: Some(thread_id),
        message: "the agent stopped".to_owned(),
        usage_limit: false,
    }
}

fn click(app: &mut Harness, thread_id: i64) {
    click_from(app, thread_id, Some(DaemonId::Local));
}

fn click_from(app: &mut Harness, thread_id: i64, machine: Option<DaemonId>) {
    let clicked = Clicked {
        thread_id: Some(thread_id),
        machine,
    };
    app.change(|state| alerts::open(state, &clicked));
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

const ARCHDUCTOR: Route = Route::Archductor {
    id: fixtures::FIRST_ARCHDUCTOR,
};

fn toasts(state: &AppState) -> String {
    state.overlays.toasts.messages().join("|")
}

/// Answer the one request that maps every open chat to its workspace.
fn serve_snapshot(daemon: &FakeDaemon, workspace: &str, thread_id: i64) {
    let thread = ArchcarChatThread {
        id: thread_id,
        provider: "claude".to_owned(),
        title: "Retry queue".to_owned(),
        status: "open".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: "1766400000".to_owned(),
        archived_at: None,
    };
    let chat_threads = BTreeMap::from([(workspace.to_owned(), vec![thread])]);
    daemon.respond(move |request| {
        matches!(request, ArchcarRequest::GetInventorySnapshot).then(|| {
            ArchcarResponse::InventorySnapshot {
                repositories: Vec::new(),
                workspaces: Vec::new(),
                chat_threads: chat_threads.clone(),
            }
        })
    });
}

#[test]
fn every_kind_of_notification_names_the_archductor() {
    let mut app = open(&chat());
    let thread_id = archductor_chat();
    app.emit(turn_completed(thread_id));
    app.emit(asks(thread_id, HOME));
    app.emit(failed(thread_id));
    app.settle();
    let said = notices(&app);
    assert_eq!(said.len(), 3, "{said:?}");
    for notice in said {
        assert_eq!(notice.title, NAMED);
        assert_eq!(notice.thread_id, Some(thread_id));
        assert_eq!(notice.machine, DaemonId::Local);
    }
}

/// The list of Archductors is a read of its own and the slowest; an
/// Archductor can finish before it lands, or be made elsewhere after it.
#[test]
fn an_archductor_the_app_has_not_listed_is_still_named() {
    let chat = chat();
    let daemon = chat.daemon();
    let everyone = fixtures::inventory().archductors;
    daemon.update_inventory(|inventory| inventory.archductors.clear());
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(workspace(fixtures::FIRST_WORKSPACE))
        .start();
    app.daemon
        .update_inventory(|inventory| inventory.archductors = everyone);
    let thread_id = archductor_chat();
    app.emit(super::session_started(thread_id, HOME));
    app.emit(turn_completed(thread_id));
    app.emit(asks(thread_id, HOME));
    app.settle();
    let titles: Vec<String> = notices(&app).into_iter().map(|said| said.title).collect();
    assert_eq!(titles, [NAMED, NAMED]);
}

/// Nothing answers for this chat: the hidden workspace's name is still
/// never shown.
#[test]
fn the_hidden_workspace_is_never_named() {
    let mut app = open(&chat());
    app.emit(asks(4_242, HOME));
    app.settle();
    let titles: Vec<String> = notices(&app).into_iter().map(|said| said.title).collect();
    assert_eq!(titles, [crate::strings::APP_NAME]);
}

#[test]
fn a_click_opens_the_archductors_chat() {
    let mut app = open(&chat());
    FakeChat::conversation(HOME, archductor_chat(), 1).serve(&app.daemon);
    app.snapshot("notification-before-click");
    click(&mut app, archductor_chat());
    assert_eq!(route(&app), ARCHDUCTOR);
    app.snapshot("notification-after-click");
    assert!(alerts::on_screen(app.state(), archductor_chat()));

    // Clicked again while it is on show: it stays.
    click(&mut app, archductor_chat());
    assert_eq!(route(&app), ARCHDUCTOR);
}

#[test]
fn a_click_opens_an_ordinary_chat_from_another_page() {
    let chat = chat();
    let mut app = open(&chat);
    let elsewhere = FakeChat::conversation(fixtures::SECOND_WORKSPACE, ELSEWHERE, 1);
    elsewhere.serve(&app.daemon);
    app.dispatch(ShellMsg::Navigate(Route::Settings));

    // Known from an event the app heard.
    app.emit(super::session_started(ELSEWHERE, fixtures::SECOND_WORKSPACE));
    click(&mut app, ELSEWHERE);
    assert_eq!(route(&app), workspace(fixtures::SECOND_WORKSPACE));
    assert!(alerts::on_screen(app.state(), ELSEWHERE));

    // And one the app has to ask about.
    serve_snapshot(&app.daemon, fixtures::FIRST_WORKSPACE, THREAD);
    app.dispatch(ShellMsg::Navigate(ARCHDUCTOR));
    click(&mut app, THREAD);
    assert_eq!(route(&app), workspace(fixtures::FIRST_WORKSPACE));
    assert!(alerts::on_screen(app.state(), THREAD));
}

/// The click that starts the app comes before anything has been read, and
/// may come before the background service answers at all.
#[test]
fn a_click_that_starts_the_app_waits_for_it_to_be_ready() {
    for (thread_id, expected) in [
        (archductor_chat(), ARCHDUCTOR),
        (THREAD, workspace(fixtures::FIRST_WORKSPACE)),
    ] {
        let daemon = chat().daemon();
        serve_snapshot(&daemon, fixtures::FIRST_WORKSPACE, THREAD);
        daemon.set_unreachable(Some("starting"));
        let mut app = Harness::builder().daemon(daemon).start();
        click(&mut app, thread_id);
        assert_eq!(route(&app), Route::Dashboard);
        assert_eq!(toasts(app.state()), "", "still starting is not a failure");

        app.daemon.set_unreachable(None);
        app.dispatch(ShellMsg::Refresh);
        app.settle();
        assert_eq!(route(&app), expected);
        assert!(alerts::on_screen(app.state(), thread_id));
    }
}

#[test]
fn a_click_that_leads_nowhere_says_so() {
    let mut app = open(&chat());
    let before = route(&app);
    serve_snapshot(&app.daemon, fixtures::FIRST_WORKSPACE, THREAD);
    click(&mut app, 4_242);
    assert!(toasts(app.state()).contains(copy::CHAT_GONE));

    // In a workspace the app does not list, as an archived one.
    serve_snapshot(&app.daemon, "put-away", 4_243);
    click(&mut app, 4_243);
    assert_eq!(route(&app), before);
    assert!(app.state().screens.workspace.alerts.opening.is_none());
}

/// Chat numbers are per machine: the same number here is another chat.
#[test]
fn a_click_from_another_machine_opens_nothing_here() {
    let mut app = open(&chat());
    let before = route(&app);
    let studio = DaemonId::Saved("studio".to_owned());
    click_from(&mut app, archductor_chat(), Some(studio));
    assert_eq!(route(&app), before);
    assert!(toasts(app.state()).contains(copy::OTHER_MACHINE));

    // One posted by a version that did not say which machine.
    click_from(&mut app, archductor_chat(), None);
    assert_eq!(route(&app), ARCHDUCTOR);
}
