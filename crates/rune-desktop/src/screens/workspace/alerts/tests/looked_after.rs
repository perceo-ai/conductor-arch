//! Chats an Archductor looks after are silent: the person hears from the
//! Archductor. `sidebar-polish` is watched by "Release watch" in every
//! fixture inventory.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::{
    ELSEWHERE, FakeChat, asks, calls, chat, chimes, finish_turn, notices, open, session_started,
};
use crate::screens::workspace::alerts::workspace_finished;
use crate::testing::{Harness, fixtures};

pub(super) const WATCHED: &str = fixtures::SECOND_WORKSPACE;

/// The app on another workspace, and the watched one's agent at work.
pub(super) fn working() -> (Harness, FakeChat) {
    let app = open(&chat());
    let watched = FakeChat::conversation(WATCHED, ELSEWHERE, 1);
    watched.serve(&app.daemon);
    let mut app = app;
    app.emit(session_started(ELSEWHERE, WATCHED));
    app.settle();
    (app, watched)
}

fn failed(thread_id: i64) -> ArchcarEvent {
    ArchcarEvent::SessionError {
        session_id: Some(thread_id + 1_000),
        thread_id: Some(thread_id),
        message: "the agent stopped".to_owned(),
        usage_limit: false,
    }
}

#[test]
fn a_watched_chat_is_silent_but_still_marked() {
    let (mut app, watched) = working();
    finish_turn(&mut app, &watched);
    app.emit(asks(ELSEWHERE, WATCHED));
    app.emit(failed(ELSEWHERE));
    app.settle();
    assert_eq!(calls(&app), []);
    assert!(workspace_finished(app.state(), WATCHED));
}

#[test]
fn the_archductor_itself_is_heard() {
    let (mut app, _watched) = working();
    let archductor = app.state().inventory.archductor(fixtures::FIRST_ARCHDUCTOR);
    let thread_id = archductor.map(|one| one.thread_id).unwrap();
    app.emit(asks(thread_id, "archductor-1"));
    app.settle();
    assert_eq!(notices(&app).len(), 1);
}

#[test]
fn pausing_the_watch_brings_the_sound_and_the_notification_back() {
    let (mut app, watched) = working();
    app.change(|state| {
        let mut archductors = state.inventory.archductors().to_vec();
        for one in &mut archductors {
            one.watch_paused = true;
        }
        state.inventory.set_archductors(archductors);
    });
    finish_turn(&mut app, &watched);
    assert_eq!(chimes(&app), 1);
    assert_eq!(notices(&app).len(), 1);
}

/// Set whether the daemon calls the Archductors running. The app is not
/// told, just as nothing announces it for real.
pub(super) fn running(app: &Harness, running: Option<bool>) {
    app.daemon.update_inventory(|inventory| {
        for one in &mut inventory.archductors {
            one.running = running;
        }
    });
}

#[test]
fn a_question_is_heard_when_the_archductor_is_down_or_has_failed() {
    // `None` is an older daemon, which does not say.
    for state in [Some(false), None] {
        let (mut app, watched) = working();
        running(&app, state);
        app.emit(asks(ELSEWHERE, WATCHED));
        app.settle();
        assert_eq!(notices(&app).len(), 1, "{state:?}: the question");
        finish_turn(&mut app, &watched);
        assert_eq!(notices(&app).len(), 2, "{state:?}: the end of the turn");
        assert!(chimes(&app) > 0, "{state:?}");
    }
}

#[test]
fn a_question_is_heard_when_the_archductors_cannot_be_read() {
    let (mut app, _watched) = working();
    app.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ListArchductors {}).then(|| ArchcarResponse::Error {
            message: "busy".to_owned(),
        })
    });
    app.emit(asks(ELSEWHERE, WATCHED));
    app.settle();
    assert_eq!(notices(&app).len(), 1);
}

#[test]
fn a_chat_goes_quiet_again_once_the_archductor_is_back() {
    let (mut app, _watched) = working();
    running(&app, Some(false));
    app.emit(failed(ELSEWHERE));
    app.settle();
    assert_eq!(notices(&app).len(), 1);
    running(&app, Some(true));
    app.emit(failed(ELSEWHERE));
    app.settle();
    assert_eq!(notices(&app).len(), 1);
}
