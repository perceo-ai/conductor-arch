//! Dragging rows into an order and filing them in sections, through the
//! pointer and through the menus.

use rune::Key;
use rune::Mods;

use crate::shell::sidebar::tests::{agreeable, changes, rows_of};
use crate::testing::Harness;

fn choose(app: &mut Harness, row: &str, item: &str) {
    app.secondary_click(row);
    app.click(&format!("context-menu-{item}"));
}

fn drag(app: &mut Harness, from: &str, to: &str) {
    app.drag_start(from);
    app.drag_to(to);
    app.drag_end();
}

/// Choose `item` from the "Arrange" submenu of a workspace's row.
fn arrange(app: &mut Harness, row: &str, item: &str) {
    choose(app, row, "arrange");
    app.click(&format!("context-menu-{item}"));
}

/// Make a section from the menu of `workspace`, which goes into it.
fn section_with(app: &mut Harness, workspace: &str, name: &str) {
    arrange(app, &format!("workspace-{workspace}"), "new-section");
    app.press(Key::Text(name.to_owned()), Mods::default());
    app.click("prompt-confirm");
}

fn rows_in(app: &Harness, group: &str) -> Vec<String> {
    let tree = app.tree();
    let group = tree.find(group).expect("the group is on screen");
    group
        .walk()
        .filter_map(|node| node.key.clone())
        .filter(|key| key.starts_with("workspace-"))
        .collect()
}

#[test]
fn a_dropped_row_goes_below_the_one_under_the_pointer() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.drag_start("workspace-payments-retry");
    app.drag_to("workspace-daemon-logs");
    let line = app
        .rect("drop-line")
        .expect("a line shows where it would go");
    let row = app.rect("workspace-daemon-logs").expect("the row is there");
    assert!(
        line[2] >= row[2] && line[3] > 0.0,
        "it spans the row: {line:?} in {row:?}"
    );
    app.snapshot("sidebar-dragging-dark");
    app.drag_end();
    assert!(!app.has("drop-line"));
    assert_eq!(
        rows_of(&app, "conductor"),
        [
            "workspace-sidebar-polish",
            "workspace-daemon-logs",
            "workspace-payments-retry",
            "workspace-fix-flaky-sync",
            "workspace-old-experiment"
        ]
    );
    assert_eq!(changes(&app), [], "the order belongs to this device");
}

#[test]
fn a_row_does_not_go_under_another_repository() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    let before = (rows_of(&app, "conductor"), rows_of(&app, "storefront"));
    drag(&mut app, "workspace-daemon-logs", "workspace-checkout-copy");
    drag(
        &mut app,
        "workspace-daemon-logs",
        "repository-storefront-heading",
    );
    let after = (rows_of(&app, "conductor"), rows_of(&app, "storefront"));
    assert_eq!(before, after);
}

#[test]
fn a_section_takes_workspaces_from_any_repository_and_gives_them_back() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    section_with(&mut app, "daemon-logs", "Review");
    assert_eq!(rows_in(&app, "section-1"), ["workspace-daemon-logs"]);
    drag(&mut app, "workspace-checkout-copy", "section-1-heading");
    assert_eq!(
        rows_in(&app, "section-1"),
        ["workspace-checkout-copy", "workspace-daemon-logs"]
    );
    app.snapshot("sidebar-sections-dark");
    app.assert_accessible();
    // Back by hand, through its repository's heading.
    drag(
        &mut app,
        "workspace-checkout-copy",
        "repository-storefront-heading",
    );
    assert!(rows_of(&app, "storefront").contains(&"workspace-checkout-copy".to_owned()));
    // Removing the section puts the other one back.
    choose(&mut app, "section-1-heading", "remove");
    assert!(!app.has("section-1"));
    assert!(rows_of(&app, "conductor").contains(&"workspace-daemon-logs".to_owned()));
}

#[test]
fn the_menu_moves_a_row_without_a_pointer_drag() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    arrange(&mut app, "workspace-sidebar-polish", "move-up");
    assert_eq!(
        rows_of(&app, "conductor")[..2],
        ["workspace-sidebar-polish", "workspace-payments-retry"]
    );
    arrange(&mut app, "workspace-sidebar-polish", "move-down");
    assert_eq!(
        rows_of(&app, "conductor")[..2],
        ["workspace-payments-retry", "workspace-sidebar-polish"]
    );
}

#[test]
fn arranging_works_from_the_keyboard_and_gives_focus_back() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.secondary_click("workspace-daemon-logs");
    app.focus("context-menu-arrange");
    app.press(Key::Right, Mods::default());
    assert_eq!(app.focused().as_deref(), Some("context-menu-move-up"));
    app.snapshot("sidebar-arrange-menu-dark");
    app.assert_accessible();
    app.press(Key::Enter, Mods::default());
    assert_eq!(rows_of(&app, "conductor")[1], "workspace-daemon-logs");
    assert_eq!(app.focused().as_deref(), Some("workspace-daemon-logs"));
}

/// Pinned rows stay above the others, so there is no place across that
/// border, and no line that promises one.
#[test]
fn a_row_is_not_offered_a_place_across_the_pinned_border() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    choose(&mut app, "workspace-payments-retry", "pin");
    let before = rows_of(&app, "conductor");
    app.drag_start("workspace-daemon-logs");
    app.drag_to("workspace-payments-retry");
    assert!(!app.has("drop-line"));
    app.drag_end();
    assert_eq!(rows_of(&app, "conductor"), before);
}
