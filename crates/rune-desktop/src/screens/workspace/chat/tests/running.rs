//! The parity sweep (WP-30A): which cards read as still running (PARITY.md
//! §1.4 "Row types"). An interrupted turn leaves its cards marked running,
//! so the mark follows the agent, not the row.

use archductor_core::archcar::protocol::ArchcarProjectionItem;
use archductor_core::session_state::AgentSessionState;

use super::{THREAD, keys, open};
use crate::strings::chat as copy;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{Harness, fixtures};

/// A card the daemon still marks as running.
fn running(chat: &FakeChat, class: &str, title: &str) -> String {
    let id = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: title.to_owned(),
        status: "running".to_owned(),
        ..item(&id, class, "")
    });
    id
}

fn says_running(harness: &Harness, id: &str) -> bool {
    let tree = harness.tree();
    let row = tree.find(&keys::row(id)).expect("the row");
    row.walk()
        .any(|node| node.role == "status" && node.name.as_deref() == Some(copy::RUNNING))
}

#[test]
fn a_card_left_running_stops_when_the_agent_does_and_a_background_task_does_not() {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("Build it and start the server.");
    let build = running(&chat, "command_card", "cargo build --release");
    let server = running(&chat, "background_card", "npm run dev");
    chat.set_session(Some((AgentSessionState::Running, false)));
    let mut harness = open(&chat);
    assert!(says_running(&harness, &build));
    assert!(says_running(&harness, &server));

    // The turn was interrupted: the agent waits, the rows still say running.
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!says_running(&harness, &build), "the agent is idle");
    assert!(says_running(&harness, &server), "it outlives the turn");

    // The session is gone, and the background task with it.
    chat.set_session(None);
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!says_running(&harness, &server));
}
