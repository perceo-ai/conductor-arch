//! The strip: tabs, their marks, opening, closing, reopening and forking.

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Mods};

use super::super::turn_footer::{menu_key, took_key};
use super::super::{Msg, closed_menu, strip, update};
use super::{
    NEXT, TALKED, WORKSPACE, finish_turn, finish_unread, open, open_in, sent, set_working, shown,
    start_turn, tab, thread,
};
use crate::commands::CommandId;
use crate::domain::ChatId;
use crate::screens::workspace::file_tab;
use crate::strings::chat_tabs as copy;
use crate::testing::chat::FakeChat;
use crate::testing::{Harness, fixtures};
use crate::theme::size;

fn three() -> Vec<archductor_core::archcar::protocol::ArchcarChatThread> {
    vec![
        thread(TALKED, "Retry queue"),
        thread(8, "Flaky sync test"),
        thread(9, "New chat"),
    ]
}

#[test]
fn one_chat_is_one_selected_tab_in_a_tab_list() {
    for dark in [true, false] {
        let builder = Harness::builder();
        let builder = if dark { builder } else { builder.light() };
        let (mut harness, _) = open_in(builder, vec![thread(TALKED, "Retry queue")]);
        let tree = harness.dump_tree("chat-tabs-one");
        let list = tree.find("chat-tabs-1").expect("the tab list");
        assert_eq!(list.role, "tab-list");
        assert_eq!(list.name.as_deref(), Some(copy::TABS_LABEL));
        let only = tree.find(&tab(TALKED)).expect("the chat's tab");
        assert_eq!(only.role, "tab");
        assert_eq!(only.name.as_deref(), Some("Retry queue"));
        assert!(only.has_state("selected"), "{:?}", only.states);
        assert_eq!(tree.find("chat-tab-close-7").unwrap().role, "button");
        harness.assert_accessible();
        let theme = if dark { "dark" } else { "light" };
        assert!(harness.snapshot(&format!("chat-tabs-one-{theme}")).exists());
    }
}

/// Half a point: layout is in fractions, the eye is not.
const NEAR: f32 = 0.5;

#[test]
fn a_tab_is_one_compact_shell_with_its_close_button_inside() {
    let long = "Investigate why the retry queue stalls after every single deploy to production";
    let (mut harness, _) = open(vec![thread(TALKED, "Retry queue"), thread(8, long)]);
    let shell = |id: i64| harness.rect(&format!("chat-tab-slot-{id}")).unwrap();
    for id in [TALKED, 8] {
        let [x, y, width, height] = shell(id);
        assert!((height - size::CHAT_TAB_BAR).abs() < NEAR, "{id}: {height}");
        assert!(width <= size::CHAT_TAB_MAX + NEAR, "{id}: {width}");
        let [close_x, close_y, close_width, close_height] =
            harness.rect(&format!("chat-tab-close-{id}")).unwrap();
        assert!((close_width - size::ICON_BUTTON).abs() < NEAR, "{id}: {close_width}");
        assert!((close_height - size::ICON_BUTTON).abs() < NEAR, "{id}: {close_height}");
        assert!(
            close_x >= x && close_x + close_width <= x + width + NEAR,
            "{id}: the button is inside the tab, side to side"
        );
        assert!(
            close_y >= y && close_y + close_height <= y + height + NEAR,
            "{id}: the button is inside the tab, top to bottom"
        );
        let [title_x, _, title_width, _] = harness.rect(&tab(id)).unwrap();
        assert!(title_x >= x - NEAR, "{id}: the title starts inside the tab");
        assert!(title_x + title_width <= close_x + NEAR, "{id}: the title ends before the button");
    }
    // A short title makes a narrow tab; a long one stops at the widest a
    // tab goes and is cut short there.
    let [short_x, _, short_width, _] = shell(TALKED);
    let [long_x, _, long_width, _] = shell(8);
    assert!(short_width < size::CHAT_TAB_MAX / 2.0, "{short_width}");
    assert!((long_width - size::CHAT_TAB_MAX).abs() < NEAR, "{long_width}");
    // Tabs sit edge to edge: nothing stands between one and the next.
    assert!((short_x + short_width - long_x).abs() < NEAR);
    harness.assert_accessible();
    assert!(harness.snapshot("chat-tabs-compact-dark").exists());
}

#[test]
fn a_running_chats_tab_has_no_mark_and_no_glyph_as_in_electron() {
    let (mut harness, chats) = open(vec![thread(TALKED, "Retry queue"), thread(8, "Flaky sync")]);
    let leads = |harness: &Harness, id: i64| {
        ["icon", "working", "mark"].map(|part| harness.has(&format!("chat-tab-{part}-{id}")))
    };
    assert_eq!(leads(&harness, 8), [false; 3], "a tab at rest is its title alone");
    let [_, _, resting, _] = harness.rect(&tab(8)).unwrap();

    let chat = start_turn(&mut harness, &chats, 8);
    // Read once, so the app knows its agent is at work.
    harness.click(&tab(8));
    harness.click(&tab(TALKED));
    assert_eq!(leads(&harness, 8), [false; 3], "nothing is drawn for work under way");
    let [_, _, working, _] = harness.rect(&tab(8)).unwrap();
    assert!((working - resting).abs() < NEAR, "{working} {resting}");
    // It is still said.
    assert_eq!(
        harness.tree().find(&tab(8)).unwrap().name.as_deref(),
        Some("Flaky sync, working")
    );
    harness.assert_accessible();

    // A turn that ends unseen is the quieter dot, as before.
    finish_turn(&mut harness, &chat, 8);
    assert_eq!(leads(&harness, 8), [false, false, true]);
}

#[test]
fn terminals_and_closed_chats_have_no_tab_and_an_unnamed_chat_has_one_name() {
    let mut threads = three();
    threads.push(archductor_core::archcar::protocol::ArchcarChatThread {
        provider: "shell".to_owned(),
        ..thread(10, "zsh")
    });
    threads.push(archductor_core::archcar::protocol::ArchcarChatThread {
        status: "closed".to_owned(),
        ..thread(11, "Old idea")
    });
    let (harness, _) = open(threads);
    assert!(harness.has(&tab(8)) && !harness.has(&tab(10)) && !harness.has(&tab(11)));
    let tree = harness.tree();
    assert_eq!(tree.find(&tab(9)).unwrap().name.as_deref(), Some(copy::NEW_CHAT));
}

#[test]
fn more_tabs_than_fit_scroll_and_keep_the_buttons_on_screen() {
    let threads = (0..14)
        .map(|n| thread(TALKED + n, &format!("Investigate the stalled queue, part {}", n + 1)))
        .collect();
    let (mut harness, _) = open_in(Harness::builder().size(900.0, 620.0), threads);
    let last = TALKED + 13;
    let inside = |harness: &Harness, key: &str| {
        let [x, _, width, _] = harness.rect(key).unwrap();
        let [strip_x, _, strip_width, _] = harness.rect("chat-tabs-scroll-1").unwrap();
        x >= strip_x - 0.5 && x + width <= strip_x + strip_width + 0.5
    };
    assert!(!inside(&harness, &tab(last)), "the last tab starts out of view");
    // The two buttons stay on screen however many tabs there are.
    for key in ["chat-new-1", "closed-chats-1-button"] {
        let [x, _, width, _] = harness.rect(key).unwrap();
        let [strip_x, _, strip_width, _] = harness.rect("chat-strip-1").unwrap();
        assert!(x >= strip_x && x + width <= strip_x + strip_width + 0.5, "{key}");
    }
    // Showing a chat brings its tab into view.
    harness.change(|state| {
        update(
            state,
            Msg::Select {
                workspace: WORKSPACE,
                chat: ChatId(last),
            },
        );
    });
    assert_eq!(shown(&harness), Some(last));
    assert!(inside(&harness, &tab(last)), "{:?}", harness.rect(&tab(last)));
    let close = format!("chat-tab-close-{last}");
    assert!(inside(&harness, &close), "its close button comes with it: {:?}", harness.rect(&close));
    harness.assert_accessible();
    assert!(harness.snapshot("chat-tabs-overflow-dark").exists());
}

#[test]
fn a_tabs_mark_and_queue_are_drawn_and_said() {
    let threads = vec![
        thread(TALKED, "Retry queue"),
        thread(8, "Flaky sync"),
        thread(9, "Rename worker"),
        thread(10, "Changelog"),
    ];
    for dark in [true, false] {
        let builder = Harness::builder();
        let builder = if dark { builder } else { builder.light() };
        let (mut harness, chats) = open_in(builder, threads.clone());
        // Chat 10 is read once, so the app knows its agent is at work.
        set_working(&harness, 10, 2);
        harness.click(&tab(10));
        harness.click(&tab(TALKED));
        harness.change(|state| {
            let tabs = &mut state.screens.workspace.chat_tabs;
            tabs.asked.insert(ChatId(8));
        });
        finish_unread(&mut harness, &chats, 9);
        let tree = harness.dump_tree("chat-tabs-states");
        let name = |id: i64| tree.find(&tab(id)).unwrap().name.clone().unwrap();
        assert_eq!(name(TALKED), "Retry queue");
        assert_eq!(name(8), "Flaky sync, needs your answer");
        assert_eq!(name(9), "Rename worker, finished");
        assert_eq!(name(10), "Changelog, working, 2 queued");
        assert!(harness.has_text("2"), "the queue count is drawn");
        assert!(harness.has("chat-tab-mark-8") && harness.has("chat-tab-mark-9"));
        assert!(harness.has("chat-tab-queue-10"));
        // Work under way draws nothing on the tab, as in the Electron app.
        assert!(!harness.has("chat-tab-mark-10"), "a working chat has no dot");
        for id in [TALKED, 8, 9, 10] {
            assert!(!harness.has(&format!("chat-tab-icon-{id}")), "{id}");
            assert!(!harness.has(&format!("chat-tab-working-{id}")), "{id}");
        }
        assert!(!harness.has("chat-tab-mark-7"), "the chat on show has no mark");
        harness.assert_accessible();
        let theme = if dark { "dark" } else { "light" };
        assert!(harness.snapshot(&format!("chat-tabs-states-{theme}")).exists());

        // Looking at a finished chat is what clears its mark.
        harness.click(&tab(9));
        harness.click(&tab(TALKED));
        let tree = harness.tree();
        assert_eq!(tree.find(&tab(9)).unwrap().name.as_deref(), Some("Rename worker"));
    }
}

#[test]
fn the_new_chat_button_opens_a_chat_and_shows_it() {
    let (mut harness, chats) = open(three());
    harness.click("chat-new-1");
    let asked = harness.daemon.requests().into_iter().find_map(|request| match request {
        ArchcarRequest::CreateChatThread { title, provider, .. } => Some((title, provider)),
        _ => None,
    });
    // The agent of the chat on show, and the one placeholder title.
    assert_eq!(asked, Some((copy::NEW_CHAT.to_owned(), "claude".to_owned())));
    assert_eq!(chats.open(), [TALKED, 8, 9, NEXT]);
    assert_eq!(shown(&harness), Some(NEXT));
    let tree = harness.tree();
    assert!(tree.find(&tab(NEXT)).unwrap().has_state("selected"));
    assert!(harness.has(&format!("chat-intro-{NEXT}")), "{:?}", harness.keys());
}

#[test]
fn the_keyboard_moves_along_the_tabs_and_shows_each() {
    let (mut harness, _) = open(three());
    harness.focus(&tab(TALKED));
    harness.press(Key::Right, Mods::default());
    assert_eq!(shown(&harness), Some(8));
    assert_eq!(harness.focused().as_deref(), Some(tab(8).as_str()));
    harness.press(Key::Right, Mods::default());
    harness.press(Key::Right, Mods::default());
    assert_eq!(shown(&harness), Some(TALKED), "the last tab wraps to the first");
    harness.press(Key::Left, Mods::default());
    assert_eq!(shown(&harness), Some(9));
}

#[test]
fn closing_the_chat_on_show_moves_to_its_neighbour() {
    let (mut harness, chats) = open(three());
    harness.click(&tab(8));
    harness.click("chat-tab-close-8");
    assert_eq!(chats.open(), [TALKED, 9]);
    assert!(!harness.has(&tab(8)));
    assert_eq!(shown(&harness), Some(9), "the chat after it");
    harness.click("chat-tab-close-9");
    assert_eq!(shown(&harness), Some(TALKED), "the chat before it, when it was last");
}

#[test]
fn closing_a_chat_that_is_not_on_show_leaves_the_one_that_is() {
    let (mut harness, _) = open(three());
    harness.click("chat-tab-close-9");
    assert_eq!(shown(&harness), Some(TALKED));
    assert!(!harness.has(&tab(9)));
}

#[test]
fn closing_the_last_chat_opens_a_new_one() {
    let (mut harness, chats) = open(vec![thread(TALKED, "Retry queue")]);
    harness.click("chat-tab-close-7");
    assert_eq!(chats.open(), [NEXT]);
    assert_eq!(shown(&harness), Some(NEXT));
    let made = sent(&harness, |request| {
        matches!(request, ArchcarRequest::CreateChatThread { .. })
    });
    assert_eq!(made, 1, "one new chat, not one per read of the list");
}

#[test]
fn a_workspace_with_no_chat_is_given_one() {
    let (harness, chats) = open(Vec::new());
    assert_eq!(chats.open(), [NEXT]);
    assert_eq!(shown(&harness), Some(NEXT));
}

#[test]
fn a_closed_chat_comes_back_from_the_menu_and_is_shown() {
    let (mut harness, chats) = open(three());
    harness.click("chat-tab-close-8");
    let menu = closed_menu::key(WORKSPACE);
    harness.click(&format!("{menu}-trigger"));
    let row = format!("{menu}-8");
    let tree = harness.dump_tree("chat-tabs-closed-menu");
    let item = tree.find(&row).expect("the closed chat's row");
    let name = item.name.clone().unwrap();
    assert!(name.starts_with("Flaky sync test · Claude"), "{name}");
    assert!(name.contains("closed"), "{name}");
    harness.assert_accessible();
    assert!(harness.snapshot("chat-tabs-closed-menu-dark").exists());

    harness.click(&row);
    assert_eq!(chats.open(), [TALKED, 8, 9]);
    assert_eq!(shown(&harness), Some(8));
    assert!(!harness.state().overlays.is_open(&menu), "the menu closed");
    // The list is read again, so the tab is back where the daemon keeps it.
    let order: Vec<i64> = crate::screens::workspace::chat_tabs::model::open_chats(
        harness.state(),
        WORKSPACE,
    )
    .iter()
    .map(|chat| chat.id.0)
    .collect();
    assert_eq!(order, [TALKED, 8, 9]);
}

#[test]
fn the_closed_chats_menu_says_when_there_are_none() {
    let (mut harness, _) = open(three());
    harness.click(&format!("{}-trigger", closed_menu::key(WORKSPACE)));
    assert!(harness.has_text(copy::NO_CLOSED_CHATS), "{:?}", harness.texts());
    harness.assert_accessible();
}

#[test]
fn forking_from_a_message_lands_in_the_new_chat() {
    let (mut harness, chats) = open(three());
    // Two finished turns: the answers are rows 5 and 10 of the fixture.
    let menu = menu_key(TALKED, "item-5");
    let trigger = format!("{menu}-trigger");
    assert!(harness.has(&trigger), "{:?}", harness.keys());
    assert!(harness.has(&format!("{}-trigger", menu_key(TALKED, "item-10"))));
    assert!(harness.has_text("1m 12s"), "{:?}", harness.texts());
    harness.assert_accessible();
    assert!(harness.snapshot("chat-turn-footer-dark").exists());

    harness.click(&trigger);
    for item in [copy::COPY_MESSAGE, copy::FORK_CHAT, copy::FORK_WORKSPACE] {
        assert!(harness.has_text(item), "{item}: {:?}", harness.texts());
    }
    harness.assert_accessible();
    assert!(harness.snapshot("chat-turn-menu-dark").exists());

    harness.click(&format!("{menu}-fork-chat"));
    assert!(!harness.state().overlays.is_open(&menu), "the menu closed");
    let asked = harness.daemon.requests().into_iter().find_map(|request| match request {
        ArchcarRequest::ForkChatThread {
            thread_id,
            through_timeline_seq,
            new_workspace,
            ..
        } => Some((thread_id, through_timeline_seq, new_workspace.is_some())),
        _ => None,
    });
    assert_eq!(asked, Some((TALKED, Some(5), false)));
    assert_eq!(chats.open(), [TALKED, 8, 9, NEXT]);
    assert_eq!(shown(&harness), Some(NEXT));
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::FORKED), "{toasts}");
}

#[test]
fn the_open_file_has_the_first_tab_and_close_closes_what_is_in_front() {
    let (mut harness, _) = open(three());
    let workspace = fixtures::FIRST_WORKSPACE.to_owned();
    let path = "crates/payments/src/retry.rs".to_owned();
    harness.change(|state| file_tab::update(state, file_tab::Msg::Open { workspace, path }));
    let file = strip::file_tab_key(WORKSPACE);
    let tree = harness.tree();
    let tab_node = tree.find(&file).expect("the file's tab");
    assert_eq!(tab_node.name.as_deref(), Some("File retry.rs"));
    assert!(tab_node.has_state("selected"));
    assert!(!tree.find(&tab(TALKED)).unwrap().has_state("selected"));
    harness.assert_accessible();
    assert!(harness.snapshot("chat-tabs-file-dark").exists());

    // Choosing a chat puts the file behind it, still in its tab.
    harness.click(&tab(8));
    assert!(harness.has(&file));
    assert!(harness.tree().find(&tab(8)).unwrap().has_state("selected"));
    harness.click(&file);
    assert!(harness.tree().find(&file).unwrap().has_state("selected"));

    // Close takes the file first, and only then a chat.
    harness.change(|state| super::super::run_command(state, CommandId::CloseChat));
    assert!(!harness.has(&file));
    let closed = sent(&harness, |request| {
        matches!(request, ArchcarRequest::CloseChatThread { .. })
    });
    assert_eq!(closed, 0);
    harness.change(|state| super::super::run_command(state, CommandId::CloseChat));
    assert!(!harness.has(&tab(8)), "then the chat on show");
}

#[test]
fn a_chat_that_cannot_be_closed_says_so_and_stays() {
    let (mut harness, _) = open(three());
    harness.daemon.respond(|request| match request {
        ArchcarRequest::CloseChatThread { .. } => {
            Some(archductor_core::archcar::protocol::ArchcarResponse::Error {
                message: "the chat is locked".to_owned(),
            })
        }
        _ => None,
    });
    harness.change(|state| {
        update(
            state,
            Msg::Close {
                workspace: WORKSPACE,
                chat: ChatId(8),
            },
        );
    });
    assert!(harness.has(&tab(8)));
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::CLOSE_FAILED), "{toasts}");
}

#[test]
fn closing_a_chat_whose_agent_is_working_asks_first() {
    let (mut harness, chats) = open(three());
    set_working(&harness, 8, 0);
    harness.click(&tab(8));
    harness.click("chat-tab-close-8");
    assert_eq!(chats.open(), [TALKED, 8, 9], "nothing closes until the answer");
    assert!(harness.has_text(copy::CLOSE_WORKING_TITLE), "{:?}", harness.texts());
    harness.assert_accessible();
    harness.click_role("button", copy::CLOSE_CONFIRM);
    assert_eq!(chats.open(), [TALKED, 9]);
}

#[test]
fn a_finished_turns_menu_copies_its_answer() {
    let (mut harness, _) = open(three());
    let menu = menu_key(TALKED, "item-5");
    harness.click(&format!("{menu}-trigger"));
    harness.click(&format!("{menu}-copy"));
    let copied = harness.take_copied().expect("the answer");
    assert!(copied.starts_with("Answer 1. The timer"), "{copied}");
    assert!(copied.ends_with("in retry.rs."), "{copied}");
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::MESSAGE_COPIED), "{toasts}");
    assert!(!harness.state().overlays.is_open(&menu), "the menu closed");
}

/// Under an older answer the time and the menu stay out of sight until the
/// answer is pointed at or the menu has the keyboard. Nothing moves.
#[test]
fn an_older_turns_line_shows_when_it_is_wanted() {
    let (mut harness, _) = open(three());
    let older = format!("{}-button", menu_key(TALKED, "item-5"));
    let newest = format!("{}-button", menu_key(TALKED, "item-10"));
    let rect = |harness: &Harness, key: &str| harness.rect(key).unwrap();
    let blank = |harness: &mut Harness, key: &str| {
        let at = rect(harness, key);
        harness.blank(&[at]) == [true]
    };
    let places = [rect(&harness, &older), rect(&harness, &newest)];
    assert!(blank(&mut harness, &older));
    assert!(!blank(&mut harness, &newest));
    // A screen reader finds both all the same.
    let tree = harness.tree();
    for key in [&older, &newest] {
        let button = tree.find(key).unwrap();
        assert_eq!(button.name.as_deref(), Some(copy::MESSAGE_ACTIONS));
        assert!(button.can("click"), "{key}");
    }

    harness.point_at("row-item-5");
    assert!(!blank(&mut harness, &older), "the answer is pointed at");
    assert!(harness.snapshot("chat-turn-footer-older-dark").exists());
    harness.point_at(&tab(TALKED));
    assert!(blank(&mut harness, &older), "the pointer left");

    harness.focus(&older);
    assert!(!blank(&mut harness, &older), "the keyboard is on the menu");
    harness.press(rune::Key::Enter, rune::Mods::default());
    assert!(harness.state().overlays.is_open(&menu_key(TALKED, "item-5")));
    assert!(!blank(&mut harness, &older), "the menu is open");
    harness.press(rune::Key::Escape, rune::Mods::default());
    assert_eq!([rect(&harness, &older), rect(&harness, &newest)], places);
    harness.assert_accessible();
}

/// Pointing at the time says when the turn ran and on which model; the menu
/// and a screen reader say it too. A turn nobody recorded says only how long.
#[test]
fn a_finished_turn_says_when_it_ran_and_on_which_model() {
    let chat = FakeChat::conversation(fixtures::FIRST_WORKSPACE, TALKED, 2);
    chat.worked(crate::ui::now() * 1_000, Some("claude-fable-5-2"));
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = Harness::builder()
        .daemon(chat.daemon())
        .route(crate::state::Route::Workspace { name })
        .start();
    let (older, newest) = (menu_key(TALKED, "item-5"), menu_key(TALKED, "item-10"));
    let said = |harness: &Harness, menu: &str| {
        harness.tree().find(&took_key(menu)).unwrap().name.clone().unwrap()
    };
    assert_eq!(said(&harness, &older), copy::took("1m 12s"));
    let details = said(&harness, &newest);
    let details = details.strip_prefix("Took 1m 12s. ").expect("the time first").to_owned();
    assert!(details.contains(" to ") && details.ends_with(" · Claude Fable 5.2"), "{details}");

    let [x, y, width, height] = harness.rect(&took_key(&newest)).unwrap();
    let shown = harness.tooltip_at(x + width / 2.0, y + height / 2.0);
    assert_eq!(shown.as_deref(), Some(details.as_str()));
    assert!(harness.snapshot("chat-turn-details-dark").exists());

    harness.click(&format!("{newest}-trigger"));
    assert!(harness.has_text(&details), "{:?}", harness.texts());
    harness.assert_accessible();
}

/// The menu works from the keyboard, and gives focus back.
#[test]
fn a_finished_turns_menu_opens_from_the_keyboard() {
    let (mut harness, _) = open(three());
    let menu = menu_key(TALKED, "item-10");
    let button = format!("{menu}-button");
    harness.focus(&button);
    harness.press(rune::Key::Enter, rune::Mods::default());
    assert!(harness.state().overlays.is_open(&menu));
    harness.press(rune::Key::Escape, rune::Mods::default());
    assert!(!harness.state().overlays.is_open(&menu));
    assert_eq!(harness.focused().as_deref(), Some(button.as_str()));
}

/// Fork (WP-30A sweep): a fork the daemon refuses says so, and the reader
/// stays on the chat they were in.
#[test]
fn a_fork_the_daemon_refuses_says_so_and_stays_put() {
    let (mut harness, _chats) = open(three());
    harness.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ForkChatThread { .. }).then(|| {
            archductor_core::archcar::protocol::ArchcarResponse::Error {
                message: "the chat is busy".to_owned(),
            }
        })
    });
    let before = shown(&harness);
    let menu = menu_key(TALKED, "item-5");
    harness.click(&format!("{menu}-trigger"));
    harness.click(&format!("{menu}-fork-chat"));
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::FORK_FAILED), "{toasts}");
    assert_eq!(shown(&harness), before);
}
