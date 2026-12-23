//! Dragging a workspace onto the panes.

use super::{LOGS, PAYMENTS, POLISH, panes, route, showing, split};
use crate::screens::workspace::DropZone;
use crate::settings::SplitDirection;
use crate::strings::workspace as copy;
use crate::testing::Harness;

#[test]
fn drop_zones_show_only_while_a_workspace_is_dragged() {
    let mut app = showing(PAYMENTS);
    assert!(!app.has("drop-zones-0"));

    app.drag_start("workspace-sidebar-polish");
    for key in ["drop-here-0", "drop-split-right", "drop-split-down"] {
        assert!(app.has(key), "{key}");
    }
    for label in [copy::DROP_HERE, copy::DROP_SPLIT_RIGHT, copy::DROP_SPLIT_DOWN] {
        assert!(app.has_text(label), "{label}");
    }
    app.drag_to("drop-split-right");
    assert_eq!(
        app.state().screens.workspace.drop_hover,
        Some(DropZone::SplitRight)
    );
    app.dump_tree("workspace-drop-zones");
    app.assert_accessible();
    assert!(app.snapshot("workspace-drop-zones-dark").exists());

    app.drag_end();
    assert!(!app.has("drop-zones-0"), "gone once it is let go");
    assert_eq!(app.state().screens.workspace.drop_hover, None);
}

#[test]
fn drop_zones_render_in_the_light_theme() {
    let mut app = Harness::builder()
        .light()
        .daemon(super::daemon())
        .route(super::workspace(PAYMENTS))
        .start();
    app.drag_start("workspace-sidebar-polish");
    app.drag_to("drop-split-down");
    assert!(app.snapshot("workspace-drop-zones-light").exists());
    app.drag_end();
}

#[test]
fn dropping_on_an_edge_opens_the_workspace_beside() {
    let mut app = showing(PAYMENTS);
    app.drag_start("workspace-sidebar-polish");
    app.drag_to("drop-split-right");
    app.drag_end();
    assert_eq!(panes(&app), (vec![1, 2], 1));
    assert_eq!(route(&app), Some(POLISH));
    assert!(app.state().nav.can_go_back(), "a place the person went");

    let mut app = showing(PAYMENTS);
    app.drag_start("workspace-sidebar-polish");
    app.drag_to("drop-split-down");
    app.drag_end();
    assert_eq!(panes(&app), (vec![1, 2], 1));
    assert_eq!(
        super::layout(app.state()).direction,
        SplitDirection::Down
    );
}

#[test]
fn dropping_on_a_pane_shows_the_workspace_there() {
    let mut app = showing(PAYMENTS);
    app.drag_start("workspace-sidebar-polish");
    app.drag_to("drop-here-0");
    app.drag_end();
    assert_eq!(panes(&app), (vec![2], 0));

    // In a split each pane is one target, and a pane is not offered its own
    // workspace.
    split(&mut app, PAYMENTS, SplitDirection::Right);
    assert_eq!(panes(&app), (vec![2, 1], 1));
    app.drag_start("workspace-daemon-logs");
    assert!(app.has("drop-here-0") && app.has("drop-here-1"));
    assert!(!app.has("drop-split-right"), "no room for a third pane");
    app.drag_to("drop-here-0");
    app.drag_end();
    assert_eq!(panes(&app), (vec![3, 1], 0));
    assert_eq!(route(&app), Some(LOGS));
}

#[test]
fn dragging_a_pane_by_its_grip_onto_the_other_trades_them() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    app.drag_start("pane-arrange-2-trigger");
    assert!(app.has("drop-here-0"));
    assert!(!app.has("drop-here-1"), "not onto itself");
    app.drag_to("drop-here-0");
    app.drag_end();
    assert_eq!(panes(&app), (vec![2, 1], 0));
    assert_eq!(route(&app), Some(POLISH));
    assert_eq!(app.state().screens.workspace.menu, None, "a drag is no press");
}
