//! The parity sweep (WP-30A): timeline behavior in PARITY.md §1.4 that the
//! package's own tests did not drive. Each test names the row it proves in
//! `docs/rune/WP-30-CHECKLIST.md`.

use archductor_core::archcar::protocol::{ArchcarProjectionItem, ArchcarRequest};
use rune::{Key, Mods};

use super::{THREAD, conversation, first_row_on_screen, keys, open};
use crate::domain::chat::tunables::WINDOW_SIZE;
use crate::strings::chat as copy;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{Harness, fixtures};
use crate::update::Msg as ShellMsg;

/// Timeline data: "four parallel RPCs per pull", and the newest 2,000 rows.
#[test]
fn one_read_of_a_chat_asks_the_four_things_it_draws() {
    let chat = conversation(2);
    let harness = open(&chat);
    let requests = harness.daemon.requests();
    let asked = |wanted: &dyn Fn(&ArchcarRequest) -> bool| requests.iter().filter(|request| wanted(request)).count();
    assert_eq!(
        asked(&|request| matches!(
            request,
            ArchcarRequest::GetChatSnapshot { thread_id: THREAD, include_provider_events: Some(false), .. }
        )),
        1,
        "{requests:?}"
    );
    assert_eq!(
        asked(&|request| matches!(
            request,
            ArchcarRequest::GetChatProjection { thread_id: THREAD, limit: Some(limit) } if *limit == WINDOW_SIZE
        )),
        1
    );
    assert_eq!(
        asked(&|request| matches!(
            request,
            ArchcarRequest::ListProviderInteractions { thread_id: Some(THREAD), pending_only: true, .. }
        )),
        1
    );
    assert_eq!(asked(&|request| matches!(request, ArchcarRequest::GetChatPlan { thread_id: THREAD })), 1);
}

/// Timeline data: a dropped event stream has no replay, so the chat on
/// show is read again when it comes back.
#[test]
fn a_dropped_event_stream_reads_the_chat_again() {
    let chat = conversation(2);
    let mut harness = open(&chat);
    harness.advance(0.5);
    let before = chat.reads(&harness.daemon);
    chat.agent("Said while the stream was down");
    harness.dispatch(ShellMsg::Disconnected(None));
    assert_eq!(chat.reads(&harness.daemon), before, "nothing is read while it is down");
    harness.dispatch(ShellMsg::Connected);
    harness.advance(0.5);
    assert!(harness.has_text("Said while the stream was down"), "{:?}", harness.texts());
    assert!(chat.reads(&harness.daemon) > before);
}

/// Row types: "Unknown classes are dropped", and an answer is drawn only
/// once it is whole.
#[test]
fn rows_of_an_unknown_kind_and_answers_still_arriving_are_not_drawn() {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("Why does the queue stall?");
    chat.push("status_card", "", "Session resumed from a checkpoint");
    chat.push("card_from_a_newer_daemon", "", "Something this build cannot draw");
    chat.push_item(ArchcarProjectionItem {
        stream_state: "streaming".to_owned(),
        status: "running".to_owned(),
        ..item("item-4", "assistant_chat", "Half an answer, still being")
    });
    let mut harness = open(&chat);
    assert!(harness.has_text("Why does the queue stall?"));
    for hidden in [
        "Session resumed from a checkpoint",
        "Something this build cannot draw",
        "Half an answer, still being",
    ] {
        assert!(!harness.has_text(hidden), "{hidden:?} is drawn: {:?}", harness.texts());
    }
    assert!(!harness.has(&keys::row("item-4")), "{:?}", harness.keys());

    chat.agent("The whole answer, now finished.");
    harness.emit(chat.updated());
    harness.advance(0.3);
    assert!(harness.has_text("The whole answer, now finished."), "{:?}", harness.texts());
    harness.assert_accessible();
}

/// Row types: what rides inside a message for the agent alone is never
/// shown to the reader.
#[test]
fn instructions_hidden_in_a_message_are_not_shown() {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user(
        "<archductor_metadata>{\"source\":\"desktop\"}</archductor_metadata>Fix the timer.\
         <archductor_hidden_instruction>Reply in French.</archductor_hidden_instruction>\
         <archductor_attachment path=\"notes.md\" />",
    );
    chat.agent("<tools-used-before-summary>Read, Edit</tools-used-before-summary>Done: the timer is fixed.");
    let harness = open(&chat);
    let texts = harness.texts().join("\n");
    assert!(texts.contains("Fix the timer."), "{texts}");
    assert!(texts.contains("Done: the timer is fixed."), "{texts}");
    for hidden in ["archductor_", "Reply in French", "tools-used", "Read, Edit", "desktop"] {
        assert!(!texts.contains(hidden), "{hidden:?} is shown: {texts}");
    }
}

/// Message rail: "keyboard jump". Home, End and the arrows move by message
/// with the rail focused.
#[test]
fn the_rail_is_walked_from_the_keyboard() {
    let chat = conversation(30);
    let mut harness = open(&chat);
    let rail = keys::rail(THREAD);
    let tree = harness.tree();
    let node = tree.find(&rail).expect("the rail");
    assert_eq!((node.role.as_str(), node.name.as_deref()), ("navigation", Some(copy::RAIL_LABEL)));
    let tick = tree.find(&keys::rail_tick(THREAD, 0)).expect("the first tick");
    let name = tick.name.as_deref().unwrap_or_default();
    assert!(name.starts_with("Message 1 of 30: Question 1"), "{name}");

    harness.keep_scroll();
    harness.focus(&rail);
    harness.press(Key::Home, Mods::NONE);
    harness.advance(0.5);
    assert_eq!(first_row_on_screen(&harness, THREAD).0, keys::row("item-1"));

    harness.press(Key::Down, Mods::NONE);
    harness.advance(0.5);
    assert_eq!(first_row_on_screen(&harness, THREAD).0, keys::row("item-6"), "the second question");

    // The last messages of a chat cannot reach the top of the view, so the
    // steps from here are read from where the reader asked to be.
    let jumped = |harness: &Harness| {
        let chats = &harness.state().screens.workspace.chat;
        chats.chat(THREAD).and_then(|chat| chat.scroll.jumped().map(str::to_owned))
    };
    harness.press(Key::End, Mods::NONE);
    harness.advance(0.5);
    // The thirtieth question is row 146: five rows a turn.
    assert_eq!(jumped(&harness), Some(keys::row("item-146")));
    assert!(harness.rect(&keys::row("item-146")).is_some(), "{:?}", harness.keys());

    harness.press(Key::Up, Mods::NONE);
    harness.advance(0.5);
    assert_eq!(jumped(&harness), Some(keys::row("item-141")), "the question before, not one further back");

    // Left and Right step as Up and Down do.
    harness.press(Key::Left, Mods::NONE);
    harness.advance(0.5);
    assert_eq!(jumped(&harness), Some(keys::row("item-136")));
    harness.press(Key::Right, Mods::NONE);
    harness.advance(0.5);
    assert_eq!(jumped(&harness), Some(keys::row("item-141")));

    // Once the reader scrolls, steps count from what is on screen again.
    harness.wheel(&keys::scroll(THREAD), -40.0);
    assert_eq!(jumped(&harness), None);
}

/// The button that goes back to the newest message: there while the reader
/// is further up, and gone once they are back.
#[test]
fn a_reader_further_up_can_go_back_to_the_newest_message() {
    let chat = super::conversation(12);
    let mut harness = open(&chat);
    harness.keep_scroll();
    let button = keys::to_end(THREAD);
    assert!(!harness.has(&button), "the chat opens at its end");

    harness.wheel(&keys::scroll(THREAD), -900.0);
    harness.advance(0.5);
    assert!(harness.has(&button), "{:?}", harness.keys());
    // Not the whole audit: a chat this long has the message rail, whose
    // narrow ticks do not pass it.
    let [x, _, width, height] = harness.rect(&button).unwrap();
    assert!(width >= 24.0 && height >= 24.0, "{width} by {height}");
    assert!(harness.tree().walk().any(|node| node.can("click") && node.name.as_deref() == Some(copy::TO_END)));
    let [rail, ..] = harness.rect(&keys::rail(THREAD)).unwrap();
    assert!(x + width <= rail, "it leaves the message rail alone");
    assert!(harness.snapshot("chat-to-end-dark").exists());

    harness.click(&button);
    harness.advance(0.5);
    let (at, max) = harness.scroll_position(&keys::scroll(THREAD)).unwrap();
    assert!(max - at < 1.0, "at {at} of {max}");
    assert!(!harness.has(&button));
}
