//! What runs in the background, above the box.

use std::time::{SystemTime, UNIX_EPOCH};

use archductor_core::archcar::protocol::{
    ArchcarBackgroundTask, ArchcarProjectionItem, ArchcarRequest, ArchcarResponse,
};
use archductor_core::session_state::AgentSessionState;

use super::super::keys;
use crate::state::Route;
use crate::strings::composer as copy;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{FakeDaemon, Harness, HarnessBuilder, fixtures};

const THREAD: i64 = 7;

fn running(chat: &FakeChat, id: &str, title: &str, class: &str, seconds: u64) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("a clock after 1970");
    let started = now.as_secs().saturating_sub(seconds) * 1_000;
    chat.push_item(ArchcarProjectionItem {
        title: title.to_owned(),
        status: "running".to_owned(),
        background_agent: class == "tool_card",
        background_task: Some(ArchcarBackgroundTask {
            id: format!("task-{id}"),
            started_at_ms: started,
            session_id: Some(chat.session_id()),
        }),
        ..item(id, class, "")
    });
}

/// An idle agent that left a server and a subagent running.
fn chat() -> FakeChat {
    let chat = FakeChat::conversation(fixtures::FIRST_WORKSPACE, THREAD, 1);
    running(&chat, "server", "npm run dev", "background_card", 7_830);
    running(&chat, "audit", "Agent Audit the retry path", "tool_card", 0);
    chat.push_item(ArchcarProjectionItem {
        title: "rg -n retry crates/".to_owned(),
        parent_id: Some("audit".to_owned()),
        ..item("audit-1", "command_card", "")
    });
    chat.push_item(ArchcarProjectionItem {
        title: "Asked subagent".to_owned(),
        parent_id: Some("audit".to_owned()),
        ..item("audit-2", "subagent_card", "Audit the retry path.")
    });
    chat.agent("The server is up, and the audit is under way.");
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    chat
}

fn open(daemon: &FakeDaemon, builder: HarnessBuilder) -> Harness {
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = builder.daemon(daemon.clone()).route(Route::Workspace { name }).start();
    harness.advance(0.5);
    harness
}

fn stops(daemon: &FakeDaemon) -> Vec<String> {
    let requests = daemon.requests().into_iter();
    requests
        .filter_map(|request| match request {
            ArchcarRequest::StopBackgroundTask { thread_id: THREAD, task_id } => Some(task_id),
            _ => None,
        })
        .collect()
}

#[test]
fn background_work_shows_its_time_and_stops_alone() {
    let chat = chat();
    let daemon = chat.daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::StopBackgroundTask { .. } => Some(ArchcarResponse::Ack),
        _ => None,
    });
    let mut harness = open(&daemon, Harness::builder());
    assert!(harness.has_text(copy::TASKS_HEADING), "{:?}", harness.texts());
    assert!(harness.has_text("2h 10m"), "{:?}", harness.texts());
    harness.assert_accessible();
    assert!(harness.snapshot("composer-tasks-dark").exists());

    harness.click(&keys::task("server", keys::STOP));
    assert_eq!(stops(&daemon), ["task-server"]);
    assert!(harness.has_text(copy::TASK_STOPPING), "{:?}", harness.texts());

    // The agent said it is over, and nothing else is.
    chat.set_status("server", "canceled");
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!harness.has(&keys::task("server", keys::ROW)));
    assert!(harness.has(&keys::task("audit", keys::ROW)));

    // With the agent gone, so is what it ran.
    chat.set_session(None);
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!harness.has_text(copy::TASKS_HEADING));

    // A new agent in the same chat did not start any of it.
    let restarted = Some((AgentSessionState::WaitingForInput, true));
    chat.set_session_as(chat.session_id() + 1, restarted);
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!harness.has_text(copy::TASKS_HEADING), "{:?}", harness.texts());

    let mut light = open(&self::chat().daemon(), Harness::builder().light());
    assert!(light.snapshot("composer-tasks-light").exists());
}

#[test]
fn a_stop_that_was_refused_says_so_and_can_be_tried_again() {
    let daemon = chat().daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::StopBackgroundTask { .. } => Some(ArchcarResponse::Error {
            message: "The agent is busy".to_owned(),
        }),
        _ => None,
    });
    let mut harness = open(&daemon, Harness::builder());
    harness.click(&keys::task("server", keys::STOP));
    harness.advance(0.1);
    assert!(harness.has_text(copy::TASK_STOP_FAILED), "{:?}", harness.texts());
    assert!(!harness.has_text(copy::TASK_STOPPING));
    harness.click(&keys::task("server", keys::STOP));
    assert_eq!(stops(&daemon).len(), 2);
}

#[test]
fn work_that_does_not_stop_says_so_and_can_be_asked_again() {
    let daemon = chat().daemon();
    // Accepted, as the agent does even for work it does not know.
    daemon.respond(|request| match request {
        ArchcarRequest::StopBackgroundTask { .. } => Some(ArchcarResponse::Ack),
        _ => None,
    });
    let mut harness = open(&daemon, Harness::builder());
    let stop = keys::task("server", keys::STOP);
    harness.click(&stop);
    harness.advance(5.0);
    assert!(harness.has_text(copy::TASK_STOPPING), "{:?}", harness.texts());
    harness.click(&stop);
    assert_eq!(stops(&daemon).len(), 1, "still waiting for the first");

    harness.advance(6.0);
    assert!(harness.has_text(copy::TASK_NOT_STOPPED), "{:?}", harness.texts());
    assert!(!harness.has_text(copy::TASK_STOPPING));
    harness.assert_accessible();
    harness.click(&stop);
    assert_eq!(stops(&daemon), ["task-server", "task-server"]);
    assert!(harness.has_text(copy::TASK_STOPPING), "{:?}", harness.texts());
}

#[test]
fn pressing_background_work_shows_it() {
    let daemon = chat().daemon();
    let mut harness = open(&daemon, Harness::builder());
    harness.click(&keys::task("audit", keys::SHOW));
    harness.settle();
    assert!(harness.has("chat-subagent-audit"), "its own tab: {:?}", harness.keys());
}
