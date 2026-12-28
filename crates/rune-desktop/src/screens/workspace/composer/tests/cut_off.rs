//! The card of a chat whose turn was cut off.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};
use archductor_core::turn_stop::{ChatStop, TurnStopCause};
use rune::{Key, Mods};

use super::desk::{Desk, THREAD, five_hour_limit};
use super::{control, input, keys};
use crate::strings::cut_off as copy;
use crate::testing::Harness;

fn cut_off(id: i64, thread_id: i64) -> ChatStop {
    ChatStop {
        id,
        thread_id,
        cause: TurnStopCause::Interrupted,
        window: None,
        resets_at: None,
        sends_at: None,
        continues_at: None,
        holds_queue: false,
        ..five_hour_limit(1_766_400_000)
    }
}

/// What was asked of the daemon: one stop, or all of them.
fn resumed(harness: &Harness) -> Vec<Option<i64>> {
    let resumed = |request| match request {
        ArchcarRequest::ContinueChat { stop_id, cancel: false, .. } => Some(Some(stop_id)),
        ArchcarRequest::ResumeInterruptedChats => Some(None),
        _ => None,
    };
    harness.daemon.requests().into_iter().filter_map(resumed).collect()
}

#[test]
fn a_turn_that_was_cut_off_is_resumed_from_its_card() {
    let desk = Desk::default();
    desk.set_limit(Some(cut_off(31, THREAD)));
    let mut harness = desk.open();
    assert!(harness.has_text(copy::TITLE), "{:?}", harness.texts());
    assert!(harness.has_text(copy::WHY));
    assert!(!harness.has(&control(keys::LIMIT)), "no usage limit");
    assert!(!harness.has(&control(keys::RESUME_ALL)), "it is the only one");
    assert!(harness.snapshot("cut-off-dark").exists());
    harness.assert_accessible();
    harness.click(&control(keys::RESUME));
    harness.settle();
    assert_eq!(resumed(&harness), [Some(31)]);
    assert!(harness.has_text(copy::CONTINUING));
    assert!(!harness.has(&control(keys::RESUME)));
    assert_eq!(harness.focused(), Some(input()));
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(resumed(&harness).len(), 1);
    // The turn began.
    desk.set_limit(None);
    harness.emit(ArchcarEvent::ChatStopChanged { thread_id: THREAD });
    harness.settle();
    assert!(!harness.has(&control(keys::CUT_OFF)));
}

#[test]
fn every_chat_that_was_cut_off_is_resumed_at_once() {
    let desk = Desk::default();
    desk.set_limit(Some(cut_off(31, THREAD)));
    let going_on = ChatStop { can_continue: false, continuing: true, ..cut_off(34, 93) };
    let limited = ChatStop { id: 35, thread_id: 94, ..five_hour_limit(1_766_400_000) };
    desk.set_other_stops(vec![cut_off(32, 91), cut_off(33, 92), going_on, limited]);
    let mut harness = desk.open();
    assert!(harness.has_text("Resume all 3"), "{:?}", harness.texts());
    assert!(harness.snapshot("cut-off-all-dark").exists());
    harness.assert_accessible();
    let mut light = desk.open_in(Harness::builder().light());
    assert!(light.snapshot("cut-off-all-light").exists());
    harness.click(&control(keys::RESUME_ALL));
    harness.settle();
    assert_eq!(resumed(&harness), [None]);
    assert!(harness.has_text(copy::CONTINUING));
}

/// It may be what ended the service, so it is resumed only by itself.
#[test]
fn a_chat_cut_off_again_is_not_resumed_with_the_others() {
    let again = |id, thread_id| ChatStop { cut_off_again: true, ..cut_off(id, thread_id) };
    let desk = Desk::default();
    desk.set_limit(Some(again(31, THREAD)));
    desk.set_other_stops(vec![cut_off(32, 91)]);
    let mut harness = desk.open();
    assert!(harness.has_text(copy::AGAIN), "{:?}", harness.texts());
    assert!(harness.has(&control(keys::RESUME)));
    assert!(!harness.has(&control(keys::RESUME_ALL)));
    assert!(harness.snapshot("cut-off-again-dark").exists());
    harness.assert_accessible();

    // Nor counted by the others.
    desk.set_limit(Some(cut_off(31, THREAD)));
    desk.set_other_stops(vec![cut_off(32, 91), again(33, 92)]);
    assert!(desk.open().has_text("Resume all 2"));
}

#[test]
fn a_chat_that_cannot_be_resumed_says_so_and_keeps_its_button() {
    let desk = Desk::default();
    desk.set_limit(Some(cut_off(31, THREAD)));
    let mut harness = desk.open();
    desk.refuse(true);
    harness.click(&control(keys::RESUME));
    harness.settle();
    assert!(harness.has_text(copy::FAILED), "{:?}", harness.texts());
    assert!(harness.has(&control(keys::RESUME)));
}
