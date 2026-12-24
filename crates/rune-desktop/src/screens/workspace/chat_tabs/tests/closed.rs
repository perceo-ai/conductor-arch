//! The closed-chats list keeps up with chats closed from another surface.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};

use super::{TALKED, WORKSPACE, open, sent, thread};
use crate::testing::{Harness, fixtures};

fn closed_reads(harness: &Harness) -> usize {
    sent(harness, |request| {
        matches!(request, ArchcarRequest::ListClosedChatThreads { .. })
    })
}

fn closed_ids(harness: &Harness) -> Vec<i64> {
    let closed = &harness.state().screens.workspace.chat_tabs.closed;
    let listed = closed.get(&WORKSPACE).and_then(|closed| closed.value());
    listed.map_or_else(Vec::new, |threads| threads.iter().map(|thread| thread.id).collect())
}

#[test]
fn a_chat_closed_elsewhere_joins_the_closed_list_when_the_chats_are_listed_again() {
    let (mut harness, chats) = open(vec![
        thread(TALKED, "Retry queue"),
        thread(8, "Flaky sync test"),
        thread(9, "Rename worker"),
    ]);
    assert_eq!(closed_reads(&harness), 1, "read with the first listing");
    assert_eq!(closed_ids(&harness), Vec::<i64>::new());

    // Another surface closes a chat. The daemon says only that the
    // inventory moved, and the app lists the workspace's chats again.
    chats.set_status(9, "closed");
    harness.emit(ArchcarEvent::InventoryChanged {
        scope: "workspace".to_owned(),
        workspace: Some(fixtures::FIRST_WORKSPACE.to_owned()),
        repository: None,
    });
    assert_eq!(chats.open(), [TALKED, 8]);
    let open: Vec<i64> = super::super::model::open_chats(harness.state(), WORKSPACE)
        .iter()
        .map(|chat| chat.id.0)
        .collect();
    assert_eq!(open, [TALKED, 8], "the open list was read again");
    assert_eq!(closed_reads(&harness), 2, "and so was the closed list");
    assert_eq!(closed_ids(&harness), [9]);
}
