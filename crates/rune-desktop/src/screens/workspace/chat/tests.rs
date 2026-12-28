//! The chat timeline, driven through the harness against a fake daemon.

mod bench;
mod bubble;
mod cards;
mod parity;
mod scroll;
mod sweep;

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarEvent, ArchcarRequest, ArchcarResponse,
};
use archductor_core::session_state::AgentSessionState;

use super::state::Load;
use super::update::{MarkStep, Msg, update};
use super::keys;
use super::scroll::Follow;
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::Msg as PaneMsg;
use crate::settings::PrefsStore;
use crate::state::Route;
use crate::strings::chat as copy;
use crate::testing::chat::FakeChat;
use crate::testing::scratch::Scratch;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::{Msg as ShellMsg, flush_prefs};

pub const THREAD: i64 = 7;
/// Scroll positions are compared to the nearest point.
const NEAR: f64 = 1.5;

pub fn open(chat: &FakeChat) -> Harness {
    open_in(chat, Harness::builder())
}

fn open_in(chat: &FakeChat, builder: crate::testing::HarnessBuilder) -> Harness {
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    builder
        .daemon(chat.daemon())
        .route(Route::Workspace { name })
        .start()
}

fn conversation(turns: usize) -> FakeChat {
    FakeChat::conversation(fixtures::FIRST_WORKSPACE, THREAD, turns)
}

pub fn position(harness: &Harness, thread_id: i64) -> (f64, f64) {
    harness
        .scroll_position(&keys::scroll(thread_id))
        .unwrap_or_else(|| panic!("chat {thread_id} is not on screen: {:?}", harness.keys()))
}

fn at_end(harness: &Harness, thread_id: i64) -> bool {
    let (offset, max) = position(harness, thread_id);
    max - offset <= NEAR
}

/// Show another of the first workspace's chats in its pane.
fn select(harness: &mut Harness, thread_id: i64) {
    let msg = PaneMsg::SelectChat {
        workspace: WorkspaceId(1),
        chat: ChatId(thread_id),
    };
    harness.change(|state| crate::screens::workspace::update(state, msg));
}

/// Make the first workspace list these chats, whether or not they can be read.
fn list(daemon: &FakeDaemon, chats: &[i64]) {
    let chats = chats.to_vec();
    daemon.respond(move |request| {
        let ArchcarRequest::ListChatThreads { workspace } = request else {
            return None;
        };
        let threads = chats.iter().map(|id| ArchcarChatThread {
            id: *id,
            provider: "claude".to_owned(),
            title: format!("Chat {id}"),
            status: "open".to_owned(),
            model: None,
            effort_mode: None,
            fast_mode: false,
            updated_at: String::new(),
            archived_at: None,
        });
        Some(ArchcarResponse::ChatThreads {
            workspace: workspace.clone(),
            threads: threads.collect(),
        })
    });
}

fn follow(harness: &Harness, thread_id: i64) -> Follow {
    let chats = &harness.state().screens.workspace.chat;
    chats.chat(thread_id).map(|chat| chat.scroll.follow()).unwrap()
}

#[test]
fn renders_every_state_dark_and_light() {
    for (mode, light) in [("dark", false), ("light", true)] {
        let builder = || {
            if light {
                Harness::builder().light()
            } else {
                Harness::builder()
            }
        };
        let empty = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
        let mut harness = open_in(&empty, builder());
        // In a workspace an empty chat opens on the new-chat intro (WP-12).
        assert!(harness.has(&format!("chat-intro-{THREAD}")), "{:?}", harness.keys());
        assert!(harness.snapshot(&format!("chat-empty-{mode}")).exists());

        let short = conversation(2);
        short.user("And does the fix need a migration?");
        short.set_session(Some((AgentSessionState::Running, false)));
        let mut harness = open_in(&short, builder());
        assert!(harness.has("chat-loader"), "{:?}", harness.keys());
        assert!(harness.snapshot(&format!("chat-short-loader-{mode}")).exists());

        let long = conversation(60);
        let mut harness = open_in(&long, builder());
        assert!(harness.has(&keys::rail(THREAD)), "{:?}", harness.keys());
        assert!(harness.snapshot(&format!("chat-long-end-rail-{mode}")).exists());
        let (_, max) = position(&harness, THREAD);
        #[allow(clippy::cast_possible_truncation)]
        harness.wheel(&keys::scroll(THREAD), -(max / 2.0) as f32);
        assert_eq!(follow(&harness, THREAD), Follow::Reading);
        assert!(harness.snapshot(&format!("chat-long-midway-{mode}")).exists());
    }
}

#[test]
fn the_list_is_a_labelled_log_and_rows_say_who_spoke() {
    let chat = conversation(3);
    let harness = open(&chat);
    let tree = harness.dump_tree("chat");
    let log = tree.find(&keys::scroll(THREAD)).expect("the list");
    assert_eq!(log.role, "log");
    assert_eq!(log.name.as_deref(), Some(copy::LOG_LABEL));
    let names: Vec<&str> = log
        .walk()
        .filter(|node| node.role == "article")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert!(
        names.iter().any(|name| name.starts_with("You: Question 3")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.starts_with("Agent: Answer 3")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.starts_with("Agent, reasoning: ")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.starts_with("Agent, read: ")),
        "{names:?}"
    );
    harness.assert_accessible();
}

#[test]
fn new_rows_keep_a_reader_at_the_end_pinned_there() {
    let chat = conversation(30);
    let mut harness = open(&chat);
    assert!(at_end(&harness, THREAD), "{:?}", position(&harness, THREAD));
    let (_, before) = position(&harness, THREAD);
    for turn in 0..3 {
        chat.agent(&format!("Late answer {turn}. {}", "More detail. ".repeat(30)));
        harness.emit(chat.updated());
        harness.advance(0.3);
    }
    let (_, after) = position(&harness, THREAD);
    assert!(after > before + 50.0, "the list grew: {before} -> {after}");
    assert!(at_end(&harness, THREAD), "{:?}", position(&harness, THREAD));
    assert_eq!(follow(&harness, THREAD), Follow::End);
}

#[test]
fn new_rows_leave_a_reader_who_scrolled_up_alone() {
    let chat = conversation(30);
    let mut harness = open(&chat);
    harness.wheel(&keys::scroll(THREAD), -900.0);
    let (reading_at, before) = position(&harness, THREAD);
    assert!(before - reading_at > 800.0, "scrolled up: {reading_at} of {before}");
    assert_eq!(follow(&harness, THREAD), Follow::Reading);
    for turn in 0..3 {
        chat.agent(&format!("Late answer {turn}. {}", "More detail. ".repeat(30)));
        harness.emit(chat.updated());
        harness.advance(0.3);
    }
    let (offset, after) = position(&harness, THREAD);
    assert!(after > before + 50.0, "the list grew: {before} -> {after}");
    assert!((offset - reading_at).abs() <= NEAR, "{reading_at} -> {offset}");
}

#[test]
fn scrolling_back_to_the_end_follows_again() {
    let chat = conversation(30);
    let mut harness = open(&chat);
    harness.wheel(&keys::scroll(THREAD), -900.0);
    assert_eq!(follow(&harness, THREAD), Follow::Reading);
    harness.wheel(&keys::scroll(THREAD), 2_000.0);
    assert_eq!(follow(&harness, THREAD), Follow::End);
    chat.agent(&"A long late answer. ".repeat(40));
    harness.emit(chat.updated());
    harness.advance(0.3);
    assert!(at_end(&harness, THREAD), "{:?}", position(&harness, THREAD));
}

fn first_row_on_screen(harness: &Harness, thread_id: i64) -> (String, f32) {
    let [_, top, _, _] = harness.rect(&keys::scroll(thread_id)).unwrap();
    harness
        .keys()
        .into_iter()
        .filter(|key| key.starts_with("row-"))
        .filter_map(|key| {
            let [_, y, _, height] = harness.rect(&key)?;
            (y >= top && height > 0.0).then_some((key, y))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("a row on screen")
}

#[test]
fn show_earlier_messages_keeps_the_row_being_read_in_place() {
    // 2,500 rows: 500 more than the app asks for at first.
    let chat = conversation(500);
    let mut harness = open(&chat);
    let button = format!("chat-show-earlier-{THREAD}");
    let chats = |harness: &Harness| harness.state().screens.workspace.chat.chat(THREAD).unwrap().len();
    assert_eq!(chats(&harness), 2_000);
    for _ in 0..40 {
        harness.wheel(&keys::scroll(THREAD), -40_000.0);
        if position(&harness, THREAD).0 <= NEAR {
            break;
        }
    }
    assert!(position(&harness, THREAD).0 <= NEAR, "{:?}", position(&harness, THREAD));
    assert!(harness.has(&button), "{:?}", harness.keys());
    assert!(harness.has_text(&copy::show_earlier(500)), "{:?}", harness.texts());
    let (row, y) = first_row_on_screen(&harness, THREAD);

    harness.click(&button);
    harness.advance(0.3);

    assert_eq!(chats(&harness), 2_500);
    assert!(!harness.has(&button), "nothing older is left");
    let [_, moved_to, _, _] = harness
        .rect(&row)
        .unwrap_or_else(|| panic!("{row} left the screen"));
    assert!((moved_to - y).abs() <= 1.5, "{row} moved from {y} to {moved_to}");
    assert!(position(&harness, THREAD).0 > 1_000.0, "older rows are above");
}

#[test]
fn each_chat_remembers_where_it_was_read() {
    let other = THREAD + 1;
    let first = conversation(30);
    let second = FakeChat::conversation(fixtures::FIRST_WORKSPACE, other, 40);
    let daemon = first.daemon();
    second.serve(&daemon);
    list(&daemon, &[THREAD, other]);
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace { name })
        .start();

    select(&mut harness, THREAD);
    harness.wheel(&keys::scroll(THREAD), -700.0);
    let (first_at, _) = position(&harness, THREAD);

    select(&mut harness, other);
    assert!(at_end(&harness, other), "a chat opens at its end");
    harness.wheel(&keys::scroll(other), -1_500.0);
    let (second_at, _) = position(&harness, other);
    assert!((first_at - second_at).abs() > 100.0);

    select(&mut harness, THREAD);
    let (back, _) = position(&harness, THREAD);
    assert!((back - first_at).abs() <= NEAR, "{first_at} -> {back}");

    select(&mut harness, other);
    let (back, _) = position(&harness, other);
    assert!((back - second_at).abs() <= NEAR, "{second_at} -> {back}");
}

/// Failure this guards: a chat behind an open file has no viewport, and the
/// new one it got afterwards opened somewhere else.
#[test]
fn a_chat_is_where_it_was_read_after_something_stood_in_front_of_it() {
    use crate::screens::workspace::{chat_tabs, file_tab};
    let chat = conversation(30);
    let mut harness = open(&chat);
    let cover = |harness: &mut Harness| {
        harness.change(|state| {
            let workspace = fixtures::FIRST_WORKSPACE.to_owned();
            let path = "README.md".to_owned();
            file_tab::update(state, file_tab::Msg::Open { workspace, path });
        });
        harness.advance(1.0);
        assert!(!harness.has(&keys::scroll(THREAD)), "the file is in front");
    };
    let cover_with_subagent = |harness: &mut Harness| {
        harness.change(|state| {
            let row = "gone".to_owned();
            let chat = ChatId(THREAD);
            chat_tabs::update(state, chat_tabs::Msg::ShowSubagent { chat, row });
        });
        harness.advance(1.0);
        assert!(!harness.has(&keys::scroll(THREAD)), "the subagent is in front");
    };
    let uncover = |harness: &mut Harness| {
        harness.click(&format!("chat-tab-{THREAD}"));
        harness.advance(1.0);
    };

    harness.wheel(&keys::scroll(THREAD), -900.0);
    let (row, y) = first_row_on_screen(&harness, THREAD);
    // Twice: what is remembered the first time has to be right as well.
    for subagent in [false, false, true, true] {
        if subagent {
            cover_with_subagent(&mut harness);
        } else {
            cover(&mut harness);
        }
        uncover(&mut harness);
        assert_eq!(follow(&harness, THREAD), Follow::Reading);
        let (row_now, y_now) = first_row_on_screen(&harness, THREAD);
        assert_eq!(row_now, row);
        assert!((y_now - y).abs() <= 1.5, "{row} moved from {y} to {y_now}");
    }

    // One that was at its end is at the new end.
    harness.click(&keys::to_end(THREAD));
    cover(&mut harness);
    chat.agent("Said behind the file");
    let event = chat.updated();
    harness.change(|state| {
        crate::update::update(state, ShellMsg::Daemon(Box::new(event)));
    });
    uncover(&mut harness);
    assert!(at_end(&harness, THREAD), "{:?}", position(&harness, THREAD));
}

#[test]
fn a_chat_is_where_it_was_read_after_a_look_at_another_page() {
    let chat = conversation(30);
    let mut harness = open(&chat);
    let visit = |harness: &mut Harness, page: Route| {
        harness.change(|state| crate::update::update(state, ShellMsg::Navigate(page)));
        harness.advance(1.0);
        assert!(!harness.has(&keys::scroll(THREAD)), "the page is in front");
    };
    let back = |harness: &mut Harness| {
        harness.change(|state| crate::update::update(state, ShellMsg::Back));
        harness.advance(1.0);
    };

    harness.wheel(&keys::scroll(THREAD), -900.0);
    let (row, y) = first_row_on_screen(&harness, THREAD);
    for page in [Route::History, Route::Settings, Route::History] {
        visit(&mut harness, page);
        back(&mut harness);
        assert_eq!(follow(&harness, THREAD), Follow::Reading);
        let (row_now, y_now) = first_row_on_screen(&harness, THREAD);
        assert_eq!(row_now, row);
        assert!((y_now - y).abs() <= 1.5, "{row} moved from {y} to {y_now}");
    }

    // One that was at its end is at the new end.
    harness.click(&keys::to_end(THREAD));
    visit(&mut harness, Route::History);
    chat.agent("Said behind the page");
    let event = chat.updated();
    harness.change(|state| {
        crate::update::update(state, ShellMsg::Daemon(Box::new(event)));
    });
    back(&mut harness);
    assert!(at_end(&harness, THREAD), "{:?}", position(&harness, THREAD));
}

#[test]
fn a_chat_is_where_it_was_read_after_a_restart() {
    use crate::screens::workspace::file_tab;
    let scratch = Scratch::new("places");
    let path = scratch.root().join("prefs.json");
    let chat = conversation(30);
    let start = || {
        let store = PrefsStore::file_without_timer(path.clone());
        open_in(&chat, Harness::builder().prefs(store))
    };
    let mut harness = start();
    harness.wheel(&keys::scroll(THREAD), -900.0);
    let (row, y) = first_row_on_screen(&harness, THREAD);
    harness.change(flush_prefs);
    drop(harness);

    // What the agent said meanwhile does not move the reader.
    chat.agent("Said while the app was closed");
    let mut harness = start();
    assert_eq!(follow(&harness, THREAD), Follow::Reading);
    let (row_now, y_now) = first_row_on_screen(&harness, THREAD);
    assert_eq!(row_now, row);
    assert!((y_now - y).abs() <= 1.5, "{row} moved from {y} to {y_now}");

    // Nor does a file opened in front of it after the restart.
    harness.change(|state| {
        let workspace = fixtures::FIRST_WORKSPACE.to_owned();
        let path = "README.md".to_owned();
        file_tab::update(state, file_tab::Msg::Open { workspace, path });
    });
    harness.advance(1.0);
    assert!(!harness.has(&keys::scroll(THREAD)), "the file is in front");
    harness.click(&format!("chat-tab-{THREAD}"));
    harness.advance(1.0);
    let (row_now, y_now) = first_row_on_screen(&harness, THREAD);
    assert_eq!(row_now, row);
    assert!((y_now - y).abs() <= 1.5, "{row} moved from {y} to {y_now}");

    // Left at its end, it opens at its end.
    harness.click(&keys::to_end(THREAD));
    assert!(at_end(&harness, THREAD), "{:?}", position(&harness, THREAD));
    harness.change(flush_prefs);
    drop(harness);
    chat.agent("And said once more");
    assert!(at_end(&start(), THREAD));
}

/// PARITY.md, WP-09 "Done when": fifty updates inside the 250 ms window are
/// two reads, one at once for the first and one when the window closes.
#[test]
fn a_burst_of_fifty_updates_is_one_read_at_once_and_one_trailing() {
    let chat = conversation(4);
    let mut harness = open(&chat);
    harness.advance(0.5);
    let before = chat.reads(&harness.daemon);
    let burst = |harness: &mut Harness, events: usize| {
        let event = chat.updated();
        harness.change(|state| {
            for _ in 0..events {
                crate::update::update(state, ShellMsg::Daemon(Box::new(event.clone())));
            }
        });
    };

    chat.agent("The first of the burst");
    burst(&mut harness, 1);
    assert_eq!(chat.reads(&harness.daemon), before + 1, "the first reads at once");
    assert!(harness.has_text("The first of the burst"));

    chat.agent("The last of the burst");
    burst(&mut harness, 49);
    harness.advance(0.5);
    assert_eq!(chat.reads(&harness.daemon), before + 2, "the rest share one read");
    assert!(harness.has_text("The last of the burst"), "{:?}", harness.texts());
}

#[test]
fn updates_closer_together_than_the_interval_wait_for_it() {
    let chat = conversation(4);
    let mut harness = open(&chat);
    harness.advance(0.5);
    let before = chat.reads(&harness.daemon);
    // Each emit settles for about an eighth of a second: twenty of them span
    // two and a half seconds, so at four reads a second, about ten.
    for _ in 0..20 {
        harness.emit(chat.updated());
    }
    let reads = chat.reads(&harness.daemon) - before;
    assert!((2..=14).contains(&reads), "{reads} reads for 20 updates");
}

#[test]
fn coming_back_to_the_window_reads_again() {
    let chat = conversation(4);
    let mut harness = open(&chat);
    harness.advance(0.5);
    let before = chat.reads(&harness.daemon);
    chat.agent("Said while you were away");
    harness.refocus_window();
    harness.advance(0.3);
    assert_eq!(chat.reads(&harness.daemon), before + 1);
    assert!(harness.has_text("Said while you were away"));
}

#[test]
fn the_loader_says_what_the_agent_is_doing() {
    let chat = conversation(2);
    let mut harness = open(&chat);
    assert!(!harness.has("chat-loader"), "an idle chat has no loader");

    chat.set_session(Some((AgentSessionState::Running, false)));
    harness.emit(chat.updated());
    harness.advance(0.3);
    let tree = harness.tree();
    let loader = tree.find("chat-loader").expect("the loader");
    assert_eq!(loader.role, "status");
    assert_eq!(loader.name.as_deref(), Some("Generating"));

    chat.set_session(Some((AgentSessionState::Starting, false)));
    harness.emit(chat.updated());
    harness.advance(0.3);
    assert!(harness.has_text("Starting"), "{:?}", harness.texts());
    harness.advance(16.0);
    assert!(harness.has_text("Still starting"), "{:?}", harness.texts());

    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    harness.emit(ArchcarEvent::TurnCompleted {
        session_id: THREAD + 1_000,
        thread_id: THREAD,
        status: None,
        duration_ms: None,
    });
    harness.advance(0.3);
    assert!(!harness.has("chat-loader"));
}

#[test]
fn a_rail_tick_brings_its_message_to_the_top() {
    let chat = conversation(30);
    let mut harness = open(&chat);
    let [_, top, _, _] = harness.rect(&keys::scroll(THREAD)).unwrap();
    harness.keep_scroll();
    harness.click(&keys::rail_tick(THREAD, 4));
    harness.advance(0.5);
    assert_eq!(follow(&harness, THREAD), Follow::Reading);
    // The fifth question is the twenty-first row.
    let [_, y, _, _] = harness.rect("row-item-21").expect("the message");
    assert!((y - top).abs() <= 40.0, "the message is at {y}, the view starts at {top}");

    harness.change(|state| {
        let step = MarkStep::Next;
        update(state, Msg::StepMark { thread_id: THREAD, step });
    });
    harness.advance(0.5);
    let [_, y, _, _] = harness.rect("row-item-26").expect("the next message");
    assert!((y - top).abs() <= 40.0, "the message is at {y}, the view starts at {top}");
}

#[test]
fn a_short_chat_has_no_rail() {
    let chat = conversation(3);
    let harness = open(&chat);
    assert!(!harness.has(&keys::rail(THREAD)));
}

#[test]
fn a_sent_message_shows_at_once_and_is_replaced_by_the_daemons_copy() {
    let chat = conversation(2);
    let mut harness = open(&chat);
    let rows = |harness: &Harness| harness.state().screens.workspace.chat.chat(THREAD).unwrap().len();
    let before = rows(&harness);
    harness.change(|state| {
        let text = "Does it need a migration?".to_owned();
        update(state, Msg::Sent { thread_id: THREAD, text });
    });
    assert!(harness.has_text("Does it need a migration?"));
    assert!(harness.has_text(copy::SENDING));
    assert!(harness.has_text("Starting"), "no session yet: {:?}", harness.texts());
    assert_eq!(rows(&harness), before + 1);

    chat.user("Does it need a migration?");
    chat.set_session(Some((AgentSessionState::Running, false)));
    harness.emit(chat.updated());
    harness.advance(0.3);
    assert!(harness.has_text("Does it need a migration?"));
    assert!(!harness.has_text(copy::SENDING));
    assert_eq!(rows(&harness), before + 1, "one copy, not two");
}

#[test]
fn a_chat_that_cannot_be_read_says_so_and_can_be_retried() {
    let other = THREAD + 1;
    let chat = conversation(2);
    let daemon = chat.daemon();
    list(&daemon, &[THREAD, other]);
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace { name })
        .start();
    select(&mut harness, other);
    assert!(harness.has("chat-failed"), "{:?}", harness.keys());
    assert!(harness.has_text(copy::LOAD_FAILED_TITLE));
    let load = |harness: &Harness| harness.state().screens.workspace.chat.chat(other).unwrap().load.clone();
    assert!(matches!(load(&harness), Load::Failed(_)));

    FakeChat::conversation(fixtures::FIRST_WORKSPACE, other, 1).serve(&harness.daemon);
    harness.click("chat-retry");
    harness.advance(0.3);
    assert_eq!(load(&harness), Load::Ready);
    assert!(harness.has(&keys::scroll(other)), "{:?}", harness.keys());
    harness.assert_accessible();
}

mod failure;
mod running;
mod wiring;
