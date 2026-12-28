//! Find in chat, driven through the harness.

use rune::{Key, Mods};

use super::super::keys;
use super::super::scroll::{Follow, Position};
use super::super::tests::{THREAD, open};
use crate::commands::{self, CommandId};
use crate::domain::chat::tunables::WINDOW_SIZE;
use crate::strings::find as copy;
use crate::testing::chat::FakeChat;
use crate::testing::{Harness, fixtures};

const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;

/// A chat of `turns` turns with one row, the answer of turn `marked`, that
/// says "heisenbug".
fn chat(turns: usize, marked: usize) -> FakeChat {
    let chat = FakeChat::new(WORKSPACE, THREAD);
    for turn in 1..=turns {
        chat.user(&format!("Question {turn}: why does the retry queue stall?"));
        chat.push("command_card", "rg -n retry_queue crates/", "");
        if turn == marked {
            chat.agent("Answer: this one is a heisenbug in the timer, not the queue.");
        } else {
            chat.agent(&format!("Answer {turn}. The timer restarts on every deploy."));
        }
    }
    chat
}

fn open_find(harness: &mut Harness) {
    harness.change_with(|app, tx| {
        assert!(commands::invoke(app, tx, CommandId::FindInChat));
    });
}

/// Type `text` into the open bar and let the search land.
fn search(harness: &mut Harness, text: &str) {
    harness.press(Key::Text(text.to_owned()), Mods::default());
    harness.advance(0.5);
}

fn place(harness: &Harness) -> (Option<usize>, usize) {
    let chats = &harness.state().screens.workspace.chat;
    chats.chat(THREAD).unwrap().find.place()
}

fn current_row(harness: &Harness) -> Option<String> {
    let chats = &harness.state().screens.workspace.chat;
    chats.chat(THREAD).unwrap().find.current_row.clone()
}

#[test]
fn the_command_opens_the_bar_with_the_caret_in_it() {
    let mut harness = open(&chat(3, 2));
    assert!(!harness.has(&keys::find(THREAD)));
    open_find(&mut harness);
    let tree = harness.dump_tree("find");
    let bar = tree.find(&keys::find(THREAD)).expect("the bar");
    assert_eq!(bar.role, "search");
    assert!(bar.names().contains(&copy::LABEL), "{:?}", bar.names());
    assert!(bar.names().contains(&copy::PREVIOUS));
    assert!(bar.names().contains(&copy::NEXT));
    assert!(bar.names().contains(&copy::CLOSE));
    assert!(
        bar.walk().any(|node| node.has_state("focused")),
        "the caret is in the bar: {bar:?}"
    );
    harness.assert_accessible();
}

#[test]
fn matches_are_counted_stepped_and_announced() {
    for (mode, light) in [("dark", false), ("light", true)] {
        let fake = chat(4, 2);
        let builder = if light {
            Harness::builder().light()
        } else {
            Harness::builder()
        };
        let name = WORKSPACE.to_owned();
        let mut harness = builder
            .daemon(fake.daemon())
            .route(crate::state::Route::Workspace { name })
            .start();
        open_find(&mut harness);
        let _ = harness.announcements();
        search(&mut harness, "timer");
        // Four answers say it; the reader is at the end, so the newest.
        assert_eq!(place(&harness), (Some(3), 4));
        assert!(harness.has_text(&copy::count(Some(3), 4, false)), "{:?}", harness.texts());
        let said = harness.announcements();
        assert!(said.iter().any(|line| line.starts_with("Match 4 of 4")), "{said:?}");
        assert!(harness.has(&format!("chat-find-{THREAD}-snippet")), "the text around the match shows");
        assert!(harness.snapshot(&format!("find-match-{mode}")).exists());

        // Return goes on and wraps; Shift+Return goes back.
        harness.press(Key::Enter, Mods::default());
        assert_eq!(place(&harness), (Some(0), 4));
        let said = harness.announcements();
        assert!(said.iter().any(|line| line.starts_with("Match 1 of 4")), "{said:?}");
        harness.press(Key::Enter, Mods { shift: true, ..Mods::default() });
        assert_eq!(place(&harness), (Some(3), 4));
        harness.click_role("button", copy::NEXT);
        assert_eq!(place(&harness), (Some(0), 4));
    }
}

#[test]
fn a_query_with_no_match_says_so() {
    let mut harness = open(&chat(3, 2));
    open_find(&mut harness);
    search(&mut harness, "zebra");
    assert_eq!(place(&harness), (None, 0));
    assert!(harness.has_text(copy::NO_RESULTS), "{:?}", harness.texts());
}

#[test]
fn a_term_five_thousand_rows_back_is_found_and_jumped_to() {
    // 2,400 turns of three rows: 7,200 rows, the term in row 2,100, which
    // is 5,100 rows before the end and far outside the rows held.
    let fake = chat(2_400, 700);
    let mut harness = open(&fake);
    let held = |harness: &Harness| {
        let chats = &harness.state().screens.workspace.chat;
        chats.chat(THREAD).unwrap().rows.len()
    };
    assert_eq!(held(&harness), WINDOW_SIZE);
    let target = keys::row("item-2100");
    {
        let chats = &harness.state().screens.workspace.chat;
        assert!(!chats.chat(THREAD).unwrap().has_row_key(&target));
    }

    let [_, top, _, _] = harness.rect(&keys::scroll(THREAD)).unwrap();
    harness.keep_scroll();
    open_find(&mut harness);
    search(&mut harness, "Heisenbug");
    harness.advance(0.5);
    harness.advance(0.5);

    assert_eq!(place(&harness), (Some(0), 1));
    assert_eq!(current_row(&harness).as_deref(), Some("item-2100"));
    let chats = &harness.state().screens.workspace.chat;
    let chat = chats.chat(THREAD).unwrap();
    assert!(chat.has_row_key(&target), "the window widened to hold the match");
    assert!(chat.rows.len() > 5_100, "{} rows held", chat.rows.len());
    assert!(!chat.find.is_searching());
    assert_eq!(chat.scroll.follow(), Follow::Reading);
    assert!(matches!(chat.scroll.saved(), Position::At(_)), "the view left the end");
    let [_, y, _, _] = harness.rect(&target).expect("the match is on screen");
    // Under the bar, which took its own height from the top of the view.
    assert!((y - top).abs() <= 120.0, "the match is at {y}, the view starts at {top}");
}

#[test]
fn closing_hands_the_keyboard_to_the_match() {
    let mut harness = open(&chat(4, 2));
    harness.keep_scroll();
    open_find(&mut harness);
    search(&mut harness, "heisenbug");
    assert_eq!(current_row(&harness).as_deref(), Some("item-6"));
    harness.press(Key::Escape, Mods::default());
    assert!(!harness.has(&keys::find(THREAD)));
    assert_eq!(harness.focused().as_deref(), Some(keys::row("item-6").as_str()));
    let chats = &harness.state().screens.workspace.chat;
    assert!(chats.chat(THREAD).unwrap().find.index.is_none(), "the history is let go");
}

#[test]
fn clearing_the_query_clears_the_matches() {
    let mut harness = open(&chat(3, 2));
    open_find(&mut harness);
    search(&mut harness, "timer");
    assert_eq!(place(&harness).1, 3);
    harness.press(Key::Backspace, Mods::default());
    for _ in 0..4 {
        harness.press(Key::Backspace, Mods::default());
    }
    harness.advance(0.5);
    assert_eq!(place(&harness), (None, 0));
    assert!(!harness.has_text(copy::NO_RESULTS), "an empty query is not a failed one");
}

#[test]
fn a_chat_that_changes_is_searched_again() {
    let fake = chat(3, 2);
    let mut harness = open(&fake);
    open_find(&mut harness);
    search(&mut harness, "heisenbug");
    assert_eq!(place(&harness), (Some(0), 1));
    fake.agent("A second heisenbug, in the scheduler.");
    harness.emit(fake.updated());
    harness.advance(1.5);
    harness.advance(0.5);
    // The reader stays on the match they were on.
    assert_eq!(place(&harness), (Some(0), 2));
    assert_eq!(current_row(&harness).as_deref(), Some("item-6"));
}

/// Find in chat (WP-30A sweep): a match in a row nested under a card lands
/// on the card, which is the row the list can show.
#[test]
fn a_match_in_a_nested_row_lands_on_the_card_that_holds_it() {
    use archductor_core::archcar::protocol::ArchcarProjectionItem;

    use crate::testing::chat::item;

    let chat = chat(2, 0);
    let parent = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: "Agent Audit the retry path".to_owned(),
        ..item(&parent, "tool_card", "")
    });
    let child = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: "rg -n zygote crates/".to_owned(),
        parent_id: Some(parent.clone()),
        ..item(&child, "command_card", "")
    });
    let mut harness = open(&chat);
    harness.keep_scroll();
    open_find(&mut harness);
    search(&mut harness, "zygote");
    assert_eq!(place(&harness).1, 1, "one row matches");
    assert_eq!(current_row(&harness).as_deref(), Some(parent.as_str()));
}

/// A chat whose first card is a subagent's with `actions` rows. The first of
/// them ran a command whose output, and only that, says "zygote".
fn chat_hiding_a_match(actions: usize) -> (FakeChat, String, String) {
    use archductor_core::archcar::protocol::ArchcarProjectionItem;

    use crate::testing::chat::item;

    let chat = chat(2, 0);
    let parent = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: "Agent Audit the retry path".to_owned(),
        ..item(&parent, "tool_card", "")
    });
    let first = format!("item-{}", chat.len() + 1);
    for step in 0..actions {
        let output = if step == 0 { "src/zygote.rs:12" } else { "nothing" };
        let id = format!("item-{}", chat.len() + 1);
        chat.push_item(ArchcarProjectionItem {
            title: format!("rg -n step_{step} crates/"),
            parent_id: Some(parent.clone()),
            ..item(&id, "command_card", output)
        });
    }
    chat.agent("Done. The last word is heisenbug.");
    (chat, parent, first)
}

#[test]
fn a_match_inside_closed_cards_is_opened_and_brought_into_view() {
    // More rows than an open card shows at first: the match is before them.
    let (chat, parent, first) = chat_hiding_a_match(70);
    let mut harness = open(&chat);
    harness.keep_scroll();
    harness.advance(0.5);
    // The reader had closed the subagent's card.
    let [_, top, _, height] = harness.rect(&keys::scroll(THREAD)).unwrap();
    harness.change(|app| {
        let msg = super::super::cards::Msg::SetOpen {
            thread_id: THREAD,
            row: parent.clone(),
            open: false,
        };
        super::super::cards::update(app, msg);
    });
    assert!(!harness.has(&keys::card_body(&parent)));
    open_find(&mut harness);
    search(&mut harness, "zygote");
    harness.advance(0.5);
    harness.advance(0.5);
    assert_eq!(place(&harness), (Some(0), 1));
    assert!(harness.has(&keys::card_body(&first)), "{:?}", harness.keys());
    let [_, y, _, _] = harness.rect(&keys::row(&first)).unwrap();
    assert!(y >= top && y < top + height, "the row is at {y}, the view is {top} to {}", top + height);
    assert!(harness.snapshot("find-hidden-match-dark").exists());

    // Moving on closes them again, as the reader had them.
    for _ in 0.."zygote".len() {
        harness.press(Key::Backspace, Mods::default());
    }
    search(&mut harness, "heisenbug");
    assert_eq!(place(&harness).1, 1);
    let chats = &harness.state().screens.workspace.chat;
    let held = chats.chat(THREAD).unwrap();
    let row = held.rows.iter().find(|row| row.id == parent).unwrap();
    assert!(!held.cards.is_open(row, &crate::domain::chat::card::Card::of(row)));
}

#[test]
fn a_card_opened_for_a_match_stays_open_when_the_bar_closes() {
    let (chat, _, first) = chat_hiding_a_match(3);
    let mut harness = open(&chat);
    harness.keep_scroll();
    open_find(&mut harness);
    search(&mut harness, "zygote");
    harness.advance(0.5);
    assert!(harness.has(&keys::card_body(&first)), "{:?}", harness.keys());
    harness.press(Key::Escape, Mods::default());
    assert!(!harness.has(&keys::find(THREAD)));
    assert!(harness.has(&keys::card_body(&first)), "the reader is reading it");
}

#[test]
fn a_card_closed_on_a_match_stays_closed_as_the_chat_grows() {
    let (chat, _, first) = chat_hiding_a_match(3);
    let mut harness = open(&chat);
    harness.keep_scroll();
    open_find(&mut harness);
    search(&mut harness, "zygote");
    harness.advance(0.5);
    assert!(harness.has(&keys::card_body(&first)), "{:?}", harness.keys());
    harness.change(|app| {
        let msg = super::super::cards::Msg::SetOpen {
            thread_id: THREAD,
            row: first.clone(),
            open: false,
        };
        super::super::cards::update(app, msg);
    });
    assert!(!harness.has(&keys::card_body(&first)));

    chat.agent("One more zygote, further down.");
    harness.emit(chat.updated());
    harness.advance(1.5);
    harness.advance(0.5);
    assert_eq!(place(&harness), (Some(0), 2), "the chat was searched again");
    assert!(!harness.has(&keys::card_body(&first)), "the reader closed it");
}

#[test]
fn a_match_a_closed_card_already_shows_leaves_the_card_closed() {
    let (chat, _, first) = chat_hiding_a_match(3);
    let mut harness = open(&chat);
    open_find(&mut harness);
    search(&mut harness, "step_0");
    assert_eq!(place(&harness), (Some(0), 1));
    assert!(!harness.has(&keys::card_body(&first)), "its line says it");
}
