//! A click on the row of the workspace that is already open goes to the
//! chat there that has waited longest.

use super::{TALKED, finish_unread, open, shown, tab, thread};
use crate::testing::fixtures;

#[test]
fn the_open_workspaces_row_goes_to_its_oldest_unread_chat() {
    let (mut harness, chats) = open(vec![
        thread(TALKED, "Retry queue"),
        thread(8, "Flaky sync test"),
        thread(9, "Docs"),
    ]);
    let row = format!("workspace-{}", fixtures::FIRST_WORKSPACE);
    harness.click(&row);
    assert_eq!(shown(&harness), Some(TALKED), "nothing to read: it stays");

    // The later tab finished first.
    finish_unread(&mut harness, &chats, 9);
    finish_unread(&mut harness, &chats, 8);
    harness.click(&row);
    harness.settle();
    assert_eq!(shown(&harness), Some(9));
    harness.click(&row);
    harness.settle();
    assert_eq!(shown(&harness), Some(8));
    harness.click(&row);
    harness.settle();
    assert_eq!(shown(&harness), Some(8), "all read");
    assert!(harness.has(&tab(TALKED)));
}
