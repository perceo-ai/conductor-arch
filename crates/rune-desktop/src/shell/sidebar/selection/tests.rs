//! Which rows a click selects.

use rune::{Key, Mods};

use super::selected;
use crate::shell::sidebar::tests::agreeable;
use crate::state::Route;
use crate::testing::Harness;
use crate::update::Msg;

fn names(app: &Harness) -> Vec<String> {
    let rows = selected(app.state());
    rows.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn command_click_adds_and_removes_rows_and_opens_nothing() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.click("workspace-daemon-logs");
    let open = app.state().nav.current().clone();
    app.click_with("workspace-checkout-copy", Mods::CMD);
    assert_eq!(
        names(&app),
        ["daemon-logs", "checkout-copy"],
        "the workspace on show counts as the first one"
    );
    assert_eq!(*app.state().nav.current(), open);
    app.snapshot("sidebar-selected-dark");
    app.assert_accessible();
    app.click_with("workspace-checkout-copy", Mods::CMD);
    assert_eq!(names(&app), ["daemon-logs"]);
}

#[test]
fn shift_click_takes_the_rows_in_between_across_repositories() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.click("workspace-old-experiment");
    app.click_with("workspace-payments-audit", Mods::SHIFT);
    assert_eq!(
        names(&app),
        ["old-experiment", "checkout-copy", "payments-audit"]
    );
    // The far end moves, the first row stays.
    app.click_with("workspace-fix-flaky-sync", Mods::SHIFT);
    assert_eq!(names(&app), ["fix-flaky-sync", "old-experiment"]);
}

#[test]
fn a_plain_click_or_escape_lets_go() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.click_with("workspace-daemon-logs", Mods::CMD);
    app.click_with("workspace-checkout-copy", Mods::CMD);
    app.focus("workspace-daemon-logs");
    app.press(Key::Escape, Mods::default());
    assert_eq!(names(&app), Vec::<String>::new());
    app.click_with("workspace-daemon-logs", Mods::CMD);
    app.click("workspace-checkout-copy");
    assert_eq!(names(&app), Vec::<String>::new());
    let route = Route::Workspace {
        name: "checkout-copy".into(),
    };
    assert_eq!(*app.state().nav.current(), route);
}

#[test]
fn rows_folded_out_of_sight_are_not_selected() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.click_with("workspace-daemon-logs", Mods::CMD);
    app.click_with("workspace-checkout-copy", Mods::CMD);
    app.dispatch(Msg::ToggleSection("repository-conductor".into()));
    assert_eq!(names(&app), ["checkout-copy"]);
}
