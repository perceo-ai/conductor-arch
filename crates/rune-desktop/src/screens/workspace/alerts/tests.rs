//! Finished edges, the sound, the mark and notifications, driven through
//! the harness against a fake daemon. The rules themselves are table-tested
//! in `domain::chat::busy` and `domain::alerts`.

mod clicks;
mod left_open;
mod looked_after;
mod next;
mod parity;

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::archcar::protocol::ArchcarEvent;
use archductor_core::background_tasks::BackgroundTask;
use archductor_core::provider_interactions::{ProviderInteractionRecord, ProviderInteractionStatus};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;

use super::{mark, on_screen, viewing, workspace_finished};
use crate::domain::alerts::Mark;
use crate::os::alerts::{AlertCall, Notice};
use crate::screens::schedules::tests as schedules;
use crate::state::Route;
use crate::testing::chat::FakeChat;
use crate::testing::{Harness, HarnessBuilder, fixtures};
use crate::update::Msg as ShellMsg;

/// A chat in the first workspace, which the app opens.
const THREAD: i64 = 7;
/// A chat in another workspace, which the app never opens.
const ELSEWHERE: i64 = 9;
/// That other workspace. No Archductor looks after it, and it has nothing
/// else to say for itself, so the mark shows: a row whose agent is asking
/// keeps that dot instead.
const QUIET_WORKSPACE: &str = "fix-flaky-sync";

const WORKING: Option<(AgentSessionState, bool)> = Some((AgentSessionState::Running, false));
const PARKED: Option<(AgentSessionState, bool)> = Some((AgentSessionState::WaitingForInput, true));

fn chat() -> FakeChat {
    FakeChat::conversation(fixtures::FIRST_WORKSPACE, THREAD, 2)
}

fn open_in(chat: &FakeChat, builder: HarnessBuilder) -> Harness {
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut app = builder
        .daemon(chat.daemon())
        .route(Route::Workspace { name })
        .start();
    app.settle();
    app
}

fn open(chat: &FakeChat) -> Harness {
    open_in(chat, Harness::builder())
}

fn turn_completed(thread_id: i64) -> ArchcarEvent {
    ArchcarEvent::TurnCompleted {
        session_id: thread_id + 1_000,
        thread_id,
        status: Some("completed".to_owned()),
        duration_ms: Some(252_000),
    }
}

fn session_started(thread_id: i64, workspace: &str) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: thread_id + 1_000,
        thread_id,
        workspace: workspace.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed: false,
        ready: false,
        runtime_state: None,
    }
}

/// The agent's turn ends: the daemon parks the session and says so.
fn finish_turn(app: &mut Harness, chat: &FakeChat) {
    chat.agent("Done.");
    chat.set_session(PARKED);
    app.emit(turn_completed(chat.thread_id()));
    app.settle();
}

fn calls(app: &Harness) -> Vec<AlertCall> {
    app.state().os.alerts.calls()
}

fn chimes(app: &Harness) -> usize {
    let calls = calls(app);
    calls.iter().filter(|call| **call == AlertCall::Chime).count()
}

fn notices(app: &Harness) -> Vec<Notice> {
    calls(app)
        .into_iter()
        .filter_map(|call| match call {
            AlertCall::Notify(notice) => Some(notice),
            AlertCall::Chime => None,
        })
        .collect()
}

fn asks(thread_id: i64, workspace: &str) -> ArchcarEvent {
    ArchcarEvent::ProviderInteractionRequested {
        interaction: ProviderInteractionRecord {
            id: "ask-1".to_owned(),
            provider_key: "claude".to_owned(),
            workspace: workspace.to_owned(),
            thread_id,
            session_id: thread_id + 1_000,
            native_session_id: None,
            native_id: "native".to_owned(),
            kind: ProviderInteractionKind::Permission,
            title: "Approve command?".to_owned(),
            detail: "cargo test".to_owned(),
            questions: Vec::new(),
            auto_resolution_ms: None,
            plan_path: None,
            native_request: ().into(),
            request_fingerprint: "fp".to_owned(),
            status: ProviderInteractionStatus::Pending,
            resolution: None,
            native_response: None,
            error: None,
            created_at: "1".to_owned(),
            resolved_at: None,
            consumed_at: None,
        },
    }
}

fn task(status: &str) -> ArchcarEvent {
    ArchcarEvent::BackgroundTaskUpdated {
        task: BackgroundTask {
            id: 4,
            repository_name: "conductor".to_owned(),
            workspace_name: Some(fixtures::FIRST_WORKSPACE.to_owned()),
            task_id: None,
            title: "Tidy the changelog".to_owned(),
            prompt: String::new(),
            provider: "claude".to_owned(),
            status: status.to_owned(),
            run_checks: true,
            open_pr: false,
            draft_pr: true,
            detail: "Checks passed".to_owned(),
            error: None,
            created_at: "1".to_owned(),
            updated_at: "1".to_owned(),
        },
    }
}

#[test]
fn a_schedule_that_paused_itself_is_said_whatever_is_on_screen() {
    let mut app = open(&chat());
    app.set_window_focused(false);
    let mut schedule = schedules::list().schedules.remove(2);
    if let Some(run) = &mut schedule.last_run {
        run.thread_id = Some(THREAD);
    }
    app.emit(ArchcarEvent::SchedulePausedItself { schedule });
    app.settle();
    let notices = notices(&app);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].title, "Dependency check");
    assert!(notices[0].body.contains("It failed 3 times in a row"));
    assert_eq!(notices[0].thread_id, Some(THREAD), "a click opens the run");
}

#[test]
fn a_finished_turn_chimes_once() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    assert_eq!(chimes(&app), 0, "opening a working chat is only a baseline");

    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 1);

    // Reading the idle chat again, for any reason, is not another finish.
    app.emit(chat.updated());
    app.settle();
    app.dispatch(ShellMsg::Resync);
    app.settle();
    assert_eq!(chimes(&app), 1);

    chat.set_session(WORKING);
    app.emit(chat.updated());
    app.settle();
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 2, "the next turn is the next finish");
}

#[test]
fn opening_the_app_on_an_idle_chat_is_silent() {
    let chat = chat();
    chat.set_session(PARKED);
    let mut app = open(&chat);
    app.dispatch(ShellMsg::Resync);
    app.settle();
    assert_eq!(calls(&app), []);
}

#[test]
fn a_turn_too_short_to_be_read_busy_still_chimes() {
    let chat = chat();
    chat.set_session(PARKED);
    let mut app = open(&chat);
    // The turn started and ended between two reads: only its end is said.
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 1);
}

#[test]
fn the_sound_can_be_turned_off_and_kept_quiet_for_the_chat_on_screen() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    app.change(|state| state.prefs.sounds.quiet_when_viewing = true);
    assert!(viewing(app.state(), THREAD));
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 0, "quiet for the chat being looked at");

    // Away from the window, the same chat is not being looked at.
    app.set_window_focused(false);
    chat.set_session(WORKING);
    app.emit(chat.updated());
    app.settle();
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 1);

    app.change(|state| state.prefs.sounds.turn_finished = false);
    chat.set_session(WORKING);
    app.emit(chat.updated());
    app.settle();
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 1, "off is off");
}

#[test]
fn do_not_disturb_holds_the_sound_but_not_the_mark() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    app.state().os.alerts.set_interruptions_allowed(Some(false));
    app.set_window_focused(false);
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 0);
    assert_eq!(mark(app.state(), THREAD), Some(Mark::Finished));

    app.state().os.alerts.set_interruptions_allowed(Some(true));
    chat.set_session(WORKING);
    app.emit(chat.updated());
    app.settle();
    assert_eq!(mark(app.state(), THREAD), None, "back at work");
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 1);
}

#[test]
fn a_finished_chat_is_marked_until_it_is_seen() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    app.set_window_focused(false);
    finish_turn(&mut app, &chat);
    let workspace = fixtures::FIRST_WORKSPACE;
    assert_eq!(mark(app.state(), THREAD), Some(Mark::Finished));
    assert!(workspace_finished(app.state(), workspace));
    assert!(!workspace_finished(app.state(), QUIET_WORKSPACE));
    // The sidebar says so where the row's git glyph is, not at its end.
    let row = format!("workspace-{workspace}");
    let slot = app.rect_in(&row, "avatar").expect("the lead slot");
    let dot = app.rect_in(&row, "finished").expect("the finished dot");
    assert!(
        dot[0] >= slot[0] && dot[0] + dot[2] <= slot[0] + slot[2],
        "the dot at {dot:?} is in the lead slot at {slot:?}"
    );
    assert!(app.rect_in(&row, "status").is_none(), "nothing at the end");

    // Coming back to the window with the chat on screen is seeing it.
    app.set_window_focused(true);
    app.settle();
    assert_eq!(mark(app.state(), THREAD), None);
    assert!(!workspace_finished(app.state(), workspace));
    assert!(app.rect_in(&row, "finished").is_none(), "the glyph is back");
}

#[test]
fn a_chat_finished_while_on_screen_is_never_left_marked() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    assert!(on_screen(app.state(), THREAD));
    finish_turn(&mut app, &chat);
    assert_eq!(mark(app.state(), THREAD), None);
}

#[test]
fn a_chat_the_app_never_opened_chimes_and_marks_its_workspace() {
    let chat = chat();
    let mut app = open(&chat);
    let elsewhere = FakeChat::conversation(QUIET_WORKSPACE, ELSEWHERE, 1);
    elsewhere.serve(&app.daemon);
    elsewhere.set_session(WORKING);
    app.emit(session_started(ELSEWHERE, QUIET_WORKSPACE));
    app.settle();
    assert_eq!(chimes(&app), 0);

    finish_turn(&mut app, &elsewhere);
    assert_eq!(chimes(&app), 1);
    assert!(workspace_finished(app.state(), QUIET_WORKSPACE));
    assert!(
        app.state().screens.workspace.chat.chat(ELSEWHERE).is_none(),
        "listening for a finish does not open the chat"
    );

    // The row says so, to the eye and to a screen reader.
    let tree = app.dump_tree("alerts-finished-elsewhere");
    let row = tree
        .find(&format!("workspace-{QUIET_WORKSPACE}"))
        .unwrap();
    let said = row.description.as_deref().unwrap_or_default();
    assert!(
        said.contains(crate::strings::alerts::FINISHED),
        "the row says: {said}"
    );
    app.assert_accessible();

    // Going there is seeing it.
    let name = QUIET_WORKSPACE.to_owned();
    app.dispatch(ShellMsg::Navigate(Route::Workspace { name }));
    app.settle();
    assert!(!workspace_finished(app.state(), QUIET_WORKSPACE));
}

#[test]
fn a_session_ending_in_a_chat_never_opened_is_a_finish() {
    let chat = chat();
    let mut app = open(&chat);
    app.emit(session_started(ELSEWHERE, QUIET_WORKSPACE));
    app.settle();
    app.emit(ArchcarEvent::SessionExited {
        session_id: ELSEWHERE + 1_000,
        exit_code: Some(0),
    });
    app.settle();
    assert_eq!(chimes(&app), 1);
    // A session the app never heard start says nothing when it goes.
    app.emit(ArchcarEvent::SessionExited {
        session_id: 55,
        exit_code: Some(0),
    });
    app.settle();
    assert_eq!(chimes(&app), 1);
}

#[test]
fn the_chat_on_screen_in_a_focused_window_does_not_notify() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    finish_turn(&mut app, &chat);
    app.emit(asks(THREAD, fixtures::FIRST_WORKSPACE));
    app.emit(task("ready"));
    app.emit(ArchcarEvent::SessionError {
        session_id: None,
        thread_id: None,
        message: "the agent stopped".to_owned(),
        usage_limit: false,
    });
    app.settle();
    assert_eq!(notices(&app), []);
}

#[test]
fn away_from_the_window_every_one_of_the_four_events_notifies() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    app.set_window_focused(false);

    finish_turn(&mut app, &chat);
    app.emit(asks(THREAD, fixtures::FIRST_WORKSPACE));
    app.emit(ArchcarEvent::SessionError {
        session_id: Some(THREAD + 1_000),
        thread_id: Some(THREAD),
        message: "the agent\n  stopped".to_owned(),
        usage_limit: false,
    });
    app.emit(task("ready"));
    app.emit(task("running"));
    app.settle();

    let where_ = format!("{} \u{b7} Retry queue", fixtures::FIRST_WORKSPACE);
    let said: Vec<(String, String, String)> = notices(&app)
        .into_iter()
        .map(|notice| (notice.id, notice.title, notice.body))
        .collect();
    let expected = [
        (
            "turn-1007-7-completed",
            where_.as_str(),
            "Done in 4m 12s \u{b7} Claude",
        ),
        (
            "interaction-ask-1",
            where_.as_str(),
            "Needs you: Approve command? \u{2014} cargo test",
        ),
        (
            "session-error-1007-7",
            where_.as_str(),
            "Failed: the agent stopped",
        ),
        (
            "background-task-4-ready",
            "payments-retry \u{b7} Tidy the changelog",
            "Task ready: Checks passed",
        ),
    ];
    let expected: Vec<(String, String, String)> = expected
        .into_iter()
        .map(|(id, title, body)| (id.to_owned(), title.to_owned(), body.to_owned()))
        .collect();
    assert_eq!(said, expected, "a task still running says nothing");
    assert_eq!(notices(&app).first().and_then(|first| first.thread_id), Some(THREAD));
}

#[test]
fn a_chat_in_another_workspace_notifies_even_with_the_window_focused() {
    let chat = chat();
    let mut app = open(&chat);
    let elsewhere = FakeChat::conversation(QUIET_WORKSPACE, ELSEWHERE, 1);
    elsewhere.serve(&app.daemon);
    app.emit(session_started(ELSEWHERE, QUIET_WORKSPACE));
    finish_turn(&mut app, &elsewhere);

    let said = notices(&app);
    let [notice] = said.as_slice() else {
        panic!("one notification, got {said:?}");
    };
    assert_eq!(
        notice.title,
        format!("{QUIET_WORKSPACE} \u{b7} Retry queue")
    );
    assert_eq!(notice.thread_id, Some(ELSEWHERE));
}

#[test]
fn a_chat_nothing_is_known_about_is_never_called_by_its_number() {
    let chat = chat();
    let mut app = open(&chat);
    app.emit(turn_completed(4_242));
    app.settle();
    let said = notices(&app);
    let [notice] = said.as_slice() else {
        panic!("one notification, got {said:?}");
    };
    assert_eq!(notice.title, crate::strings::APP_NAME);
    assert_eq!(notice.body, "Done in 4m 12s");
}

#[test]
fn an_archductor_chat_is_named_as_the_archductor() {
    let chat = chat();
    let mut app = open(&chat);
    let archductor = fixtures::FIRST_ARCHDUCTOR;
    let thread_id = app
        .state()
        .inventory
        .archductor(archductor)
        .map(|archductor| archductor.thread_id)
        .unwrap();
    // The hidden workspace its chat lives in is never shown.
    app.emit(asks(thread_id, "archductor-1"));
    app.settle();
    let said = notices(&app);
    let [notice] = said.as_slice() else {
        panic!("one notification, got {said:?}");
    };
    assert_eq!(notice.title, "Archductor \u{b7} Release watch");

    // On its own page, in a focused window, it is on screen.
    app.dispatch(ShellMsg::Navigate(Route::Archductor { id: archductor }));
    app.settle();
    assert!(on_screen(app.state(), thread_id));
    assert!(viewing(app.state(), thread_id));
    app.emit(asks(thread_id, "archductor-1"));
    app.settle();
    assert_eq!(notices(&app).len(), 1);
}

#[test]
fn another_machine_starts_with_no_marks() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    app.set_window_focused(false);
    finish_turn(&mut app, &chat);
    assert_eq!(mark(app.state(), THREAD), Some(Mark::Finished));
    app.change(|state| state.screens = crate::screens::Screens::default());
    assert_eq!(mark(app.state(), THREAD), None);
}

#[test]
fn renders_the_finished_mark_dark_and_light() {
    for (mode, builder) in [
        ("dark", Harness::builder()),
        ("light", Harness::builder().light()),
    ] {
        let chat = chat();
        let mut app = open_in(&chat, builder);
        let elsewhere = FakeChat::conversation(QUIET_WORKSPACE, ELSEWHERE, 1);
        elsewhere.serve(&app.daemon);
        app.emit(session_started(ELSEWHERE, QUIET_WORKSPACE));
        finish_turn(&mut app, &elsewhere);
        assert!(workspace_finished(app.state(), QUIET_WORKSPACE));
        assert!(app.snapshot(&format!("alerts-finished-{mode}")).exists());
    }
}
