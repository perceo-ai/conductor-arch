//! The commands that move between pages and workspaces.

use rune::{Key, Mods};

use super::{Id, MOD, MOD_ALT, focus_is_in, invoke};
use crate::commands::{available, workspace_order};
use crate::state::Route;
use crate::testing::Harness;

#[test]
fn the_page_commands_reach_every_page() {
    let mut harness = Harness::new();
    let pages = [
        (Id::GoToAttention, Route::Attention),
        (Id::GoToHistory, Route::History),
        (Id::GoToAchievements, Route::Achievements),
        (Id::GoToSchedules, Route::Schedules),
        (Id::GoToUsage, Route::Usage),
        (Id::GoToSettings, Route::Settings),
        (Id::GoToDashboard, Route::Dashboard),
    ];
    for (id, route) in pages {
        assert!(invoke(&mut harness, id), "{id:?}");
        assert_eq!(*harness.state().nav.current(), route, "{id:?}");
    }
}

#[test]
fn back_and_forward_walk_the_history_and_stop_at_its_ends() {
    let mut harness = Harness::new();
    assert!(!available(harness.state(), Id::NavigateBack));
    invoke(&mut harness, Id::GoToHistory);
    invoke(&mut harness, Id::GoToAttention);
    assert!(!available(harness.state(), Id::NavigateForward));
    harness.press(Key::Command('['), MOD);
    assert_eq!(*harness.state().nav.current(), Route::History);
    harness.press(Key::Command('['), MOD);
    assert_eq!(*harness.state().nav.current(), Route::Dashboard);
    harness.press(Key::Command('['), MOD);
    assert_eq!(
        *harness.state().nav.current(),
        Route::Dashboard,
        "no further back"
    );
    harness.press(Key::Command(']'), MOD);
    harness.press(Key::Command(']'), MOD);
    assert_eq!(*harness.state().nav.current(), Route::Attention);
}

#[test]
fn next_and_previous_workspace_wrap_and_ignore_the_archive() {
    let mut harness = Harness::new();
    let order = workspace_order(harness.state());
    assert!(
        !order.iter().any(|name| name == "shelved-idea"),
        "an archived workspace has no place in the order: {order:?}"
    );
    harness.press(Key::Down, MOD_ALT);
    assert_eq!(
        harness.state().nav.workspace(),
        order.first().map(String::as_str)
    );
    harness.press(Key::Up, MOD_ALT);
    assert_eq!(
        harness.state().nav.workspace(),
        order.last().map(String::as_str),
        "up from the first wraps to the last"
    );
    harness.press(Key::Down, MOD_ALT);
    assert_eq!(
        harness.state().nav.workspace(),
        order.first().map(String::as_str)
    );
}

#[test]
fn the_numbered_shortcuts_follow_the_sidebar_with_pins_first() {
    let mut harness = Harness::new();
    let order = workspace_order(harness.state());
    assert_eq!(order.len(), 7, "{order:?}");
    for (slot, name) in order.iter().enumerate() {
        let digit = char::from_digit(u32::try_from(slot + 1).unwrap(), 10).unwrap();
        harness.press(Key::Command(digit), MOD);
        assert_eq!(harness.state().nav.workspace(), Some(name.as_str()));
    }
    // Slots past the last workspace do nothing.
    assert!(!available(harness.state(), Id::SwitchToWorkspace8));
    harness.press(Key::Command('8'), MOD);
    assert_eq!(
        harness.state().nav.workspace(),
        order.last().map(String::as_str)
    );

    // Pinning moves a workspace to the head of its repository, and of the
    // numbering with it.
    let third = order.get(2).cloned().unwrap();
    harness.dispatch(crate::update::Msg::TogglePin(third.clone()));
    harness.press(Key::Command('1'), MOD);
    assert_eq!(harness.state().nav.workspace(), Some(third.as_str()));
}

#[test]
fn search_workspaces_opens_the_search_with_the_caret_in_its_field() {
    let mut harness = Harness::new();
    // The sidebar need not be open: the search is drawn over the window.
    harness.press(Key::Command('b'), MOD);
    assert!(!harness.state().shell.sidebar.is_open());
    harness.press(Key::Command('k'), MOD);
    assert!(harness.state().shell.palette.open);
    assert!(focus_is_in(&harness, crate::shell::palette::INPUT));
    harness.press(Key::Text("audit".into()), Mods::NONE);
    assert_eq!(harness.state().shell.palette.query.text, "audit");
}
