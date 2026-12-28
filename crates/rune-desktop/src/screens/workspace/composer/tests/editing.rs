//! Changing a message while it waits in the queue.

use archductor_core::session_state::AgentSessionState;
use rune::{Key, Mods};

use super::desk::Desk;
use super::{control, draft, input, keys, refresh, sent, type_text};
use crate::strings::composer as copy;
use crate::testing::Harness;

fn edit(harness: &mut Harness, queue_id: i64) {
    harness.click(&keys::queued_action(queue_id, keys::EDIT));
    refresh(harness);
}

fn disabled(harness: &Harness, queue_id: i64, action: &str) -> bool {
    let tree = harness.tree();
    let button = tree.find(&keys::queued_action(queue_id, action)).expect("a button");
    button.has_state("disabled")
}

#[test]
fn a_queued_message_is_edited_in_the_box_and_the_draft_comes_back() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::Running));
    desk.queue_as("Look at @crates/a/retry.rs", "Look at {retry.rs}");
    desk.queue(&["Second", "Third"]);
    let mut harness = desk.open();
    assert!(harness.has_text(copy::QUEUE_AFTER_TURN), "{:?}", harness.texts());
    type_text(&mut harness, "Half a thought");

    edit(&mut harness, 1);
    assert_eq!(draft(&harness), "Look at @crates/a/retry.rs");
    assert_eq!(harness.focused(), Some(input()));
    assert!(harness.has_text(copy::QUEUE_AFTER_EDIT), "{:?}", harness.texts());
    assert!(harness.has_text(copy::BEING_EDITED));
    for action in [keys::EDIT, keys::MOVE_DOWN, keys::SEND_NOW, keys::REMOVE] {
        assert!(disabled(&harness, 1, action), "{action}");
    }
    // The texts would trade places.
    assert!(disabled(&harness, 2, keys::MOVE_UP));
    assert!(!disabled(&harness, 3, keys::MOVE_UP));
    harness.assert_accessible();
    assert!(harness.snapshot("composer-queue-editing-dark").exists());

    type_text(&mut harness, " first");
    harness.press(Key::Enter, Mods::NONE);
    refresh(&mut harness);
    assert_eq!(desk.queued(), ["Look at @crates/a/retry.rs first", "Second", "Third"]);
    assert!(harness.has_text("Look at {retry.rs} first"), "{:?}", harness.texts());
    assert_eq!(draft(&harness), "Half a thought");
    assert_eq!(harness.focused(), Some(input()));
    assert!(!harness.has(&control(keys::EDITING)));
    assert_eq!(sent(&harness), [], "nothing was sent besides");
}

#[test]
fn escape_and_cancel_leave_the_message_as_it_was() {
    for escape in [true, false] {
        let desk = Desk::default();
        desk.queue(&["First"]);
        let mut harness = desk.open();
        edit(&mut harness, 1);
        type_text(&mut harness, ", changed");
        if escape {
            harness.press(Key::Escape, Mods::NONE);
        } else {
            harness.click(&control(keys::CANCEL_EDIT));
        }
        refresh(&mut harness);
        assert_eq!(desk.queued(), ["First"]);
        assert_eq!(draft(&harness), "");
        assert!(!harness.has(&control(keys::EDITING)));
        assert!(!harness.has_text(copy::BEING_EDITED), "the daemon was told");
        assert!(!disabled(&harness, 1, keys::EDIT));
    }
}

#[test]
fn a_refused_change_stays_in_the_box() {
    let desk = Desk::default();
    desk.queue(&["First"]);
    let mut harness = desk.open();
    edit(&mut harness, 1);
    type_text(&mut harness, ", changed");
    desk.refuse(true);
    harness.press(Key::Enter, Mods::NONE);
    refresh(&mut harness);
    assert!(harness.has_text(copy::EDIT_FAILED), "{:?}", harness.texts());
    assert_eq!(draft(&harness), "First, changed");
    desk.refuse(false);
    harness.press(Key::Enter, Mods::NONE);
    refresh(&mut harness);
    assert_eq!(desk.queued(), ["First, changed"]);
    assert!(!harness.has(&control(keys::BANNER)));
}

/// The edit took too long, or another device removed the message.
#[test]
fn a_message_that_leaves_the_queue_meanwhile_keeps_its_text_in_the_box() {
    let desk = Desk::default();
    desk.queue(&["First", "Second"]);
    let mut harness = desk.open();
    type_text(&mut harness, "Half a thought");
    edit(&mut harness, 1);
    type_text(&mut harness, ", changed");
    desk.send_first();
    refresh(&mut harness);
    assert!(harness.has_text(copy::EDIT_LATE), "{:?}", harness.texts());
    assert_eq!(draft(&harness), "First, changed\nHalf a thought");
    assert!(!harness.has(&control(keys::EDITING)));
}

#[test]
fn a_message_that_shows_something_else_than_it_sends_cannot_be_edited() {
    let desk = Desk::default();
    desk.queue_as("A long prompt about pull requests", "Create a pull request");
    let harness = desk.open();
    assert!(disabled(&harness, 1, keys::EDIT));
    assert!(harness.has_text(copy::QUEUE_HEADING));
}
