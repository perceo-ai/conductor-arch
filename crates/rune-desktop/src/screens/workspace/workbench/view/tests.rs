//! The workbench, rendered: every built-in layout in dark and light, edit
//! mode, a drag in progress, collapsed groups and the compact pane, each
//! with its element tree checked.

use super::super::model::drop::Rect;
use super::super::model::{PanelId, limits, presets};
use super::super::tests::{Presets, open_with, send};
use super::super::{Msg, active};
use crate::screens::workspace;
use crate::settings::SplitDirection;
use crate::domain::LayoutPresetId;
use crate::testing::Harness;

fn open(dark: bool) -> Harness {
    open_with(&Presets::default(), dark)
}

const MODES: [(bool, &str); 2] = [(true, "dark"), (false, "light")];

#[test]
fn every_built_in_layout_renders_dark_and_light_and_is_accessible() {
    for id in [presets::CODE, presets::WIDE, presets::REVIEW, presets::WATCH] {
        for (dark, mode) in MODES {
            let mut harness = open(dark);
            send(&mut harness, Msg::Select(LayoutPresetId(id.to_owned())));
            assert!(harness.snapshot(&format!("workbench-{id}-{mode}")).exists());
            if dark {
                let tree = harness.dump_tree(&format!("workbench-{id}"));
                for panel in active(harness.state()).layout.visible() {
                    assert!(
                        tree.find(&format!("tab-{}", panel.id())).is_some()
                            || tree.find(&format!("panel-{}", panel.id())).is_some(),
                        "{id}: {panel:?} is nowhere on screen"
                    );
                }
            }
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_pull_request_bar_is_one_row_tall_whatever_the_ratio_says() {
    let harness = open(true);
    let tree = harness.tree();
    let bar = tree.find("leaf-code-2").expect("the pull request bar's group");
    assert!(
        (bar.bounds[3] - limits::STRIP_HEIGHT).abs() < 1.0,
        "{:?}",
        bar.bounds
    );
    let panel = tree.find("panel-pr").expect("its body");
    assert_eq!(panel.role, "region", "no tab bar, so it names itself");
    assert!(tree.find("tab-pr").is_none());
}

#[test]
fn a_group_holding_one_panel_has_no_tab_bar_until_it_is_edited() {
    let mut harness = open(true);
    let tree = harness.tree();
    // Chat is alone in its group: its own strip of chat tabs is the only
    // header over it, at the very top of the group.
    assert!(tree.find("tab-chat").is_none(), "no second \"Chat\" header");
    assert!(tree.find("tabs-code-1").is_none());
    let panel = tree.find("panel-chat").expect("the chat panel");
    assert_eq!(panel.role, "region", "no tab bar, so it names itself");
    let group = tree.find("leaf-code-1").expect("chat's group");
    assert!(
        (panel.bounds[1] - group.bounds[1]).abs() < 1.0,
        "chat starts where its group does: {:?} {:?}",
        panel.bounds,
        group.bounds
    );
    // A group of several still chooses between them.
    assert!(tree.find("tab-summary").is_some() && tree.find("tab-changes").is_some());
    assert!(harness.snapshot("workbench-lone-chat").exists());

    // Editing brings the bar back: it is what the group is dragged by.
    send(&mut harness, Msg::Edit(true));
    assert!(harness.has("tab-chat") && harness.has("tabs-code-1"));
}

#[test]
fn edit_mode_renders_with_handles_hide_buttons_and_the_edit_bar() {
    for (dark, mode) in MODES {
        let mut harness = open(dark);
        send(&mut harness, Msg::Edit(true));
        harness.snapshot(&format!("workbench-edit-{mode}"));
        let tree = harness.tree();
        for key in ["layout-edit-bar", "layout-done", "layout-revert", "add-panel-button", "hide-changes", "tab-pr", "tab-terminal"] {
            assert!(tree.find(key).is_some(), "{key} missing in edit mode");
        }
        harness.assert_accessible();
        harness.click("add-panel-trigger");
        harness.snapshot(&format!("workbench-add-panel-{mode}"));
        harness.click("add-panel-todos");
        assert!(active(harness.state()).layout.visible().contains(&PanelId::Todos));
    }
}

#[test]
fn a_drag_in_progress_shows_where_the_panel_would_land() {
    for (dark, mode) in MODES {
        let mut harness = open(dark);
        send(&mut harness, Msg::Edit(true));
        // Drag the Files tab over the right edge of the chat column.
        let chat = harness.tree().find("leaf-code-1").expect("the chat group").bounds;
        let (to_x, to_y) = (chat[0] + chat[2] - 40.0, chat[1] + chat[3] / 2.0);
        harness.drag_start("tab-files");
        harness.move_pointer(to_x, to_y);
        let drag = harness.state().screens.workspace.workbench.drag.clone().expect("a drag is in progress");
        assert_eq!(drag.panel, PanelId::Files);
        let target = drag.target.expect("over a place it can go");
        let Rect { x: left, w: width, .. } = target.preview;
        assert!((left + width - (chat[0] + chat[2])).abs() < 1.0, "the right half of the chat group: {target:?}");
        harness.snapshot(&format!("workbench-drag-split-{mode}"));
        let tree = harness.dump_tree("workbench-drag");
        assert!(tree.find("drop-preview").is_some());

        // Over a tab bar it shows the slot between two tabs instead.
        let (tab_x, tab_y) = harness.center("tab-chat");
        harness.move_pointer(tab_x + 60.0, tab_y);
        harness.snapshot(&format!("workbench-drag-tab-{mode}"));
        assert!(harness.has("drop-caret"));

        harness.drag_to("tab-chat");
        harness.drag_end();
        assert!(harness.state().screens.workspace.workbench.drag.is_none());
        let moved = &active(harness.state()).layout;
        let group = moved.leaf_of(PanelId::Files).expect("files is still visible");
        assert!(group.panels.contains(&PanelId::Chat) && group.panels.len() == 2, "{group:?}");
        harness.assert_accessible();
    }
}

#[test]
fn collapsed_groups_render_as_a_header_and_as_a_rail() {
    for (dark, mode) in MODES {
        let mut harness = open(dark);
        harness.click("toggle-side");
        harness.snapshot(&format!("workbench-collapsed-{mode}"));
        let tree = harness.tree();
        let terminal = tree.find("leaf-code-4").expect("the terminal's group");
        assert!((terminal.bounds[3] - 40.0).abs() < 1.0, "a header's height: {:?}", terminal.bounds);
        for panel in [PanelId::Pr, PanelId::Summary] {
            let leaf = active(harness.state()).layout.leaf_of(panel).expect("visible").id.clone();
            send(&mut harness, Msg::Collapse { leaf, collapsed: true });
        }
        harness.snapshot(&format!("workbench-rail-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn a_pane_without_focus_shows_the_chat_column_alone() {
    for (dark, mode) in MODES {
        let mut harness = open(dark);
        let chat = active(harness.state()).layout.leaf_of(PanelId::Chat).expect("chat").id.clone();
        send(&mut harness, Msg::Edit(true));
        send(&mut harness, Msg::Collapse { leaf: chat, collapsed: true });
        send(&mut harness, Msg::Edit(false));
        // A second workspace beside it takes the focus and the workbench.
        harness.change(|app| {
            let (name, direction) = ("sidebar-polish".to_owned(), SplitDirection::Right);
            workspace::update(app, workspace::Msg::OpenInSplit { name, direction });
        });
        harness.snapshot(&format!("workbench-compact-{mode}"));
        let tree = harness.dump_tree("workbench-compact");
        let tree = tree.find("pane-workbench-1").expect("the pane without focus");
        assert!(tree.find("panel-chat").is_some(), "chat shows even though it is stored collapsed");
        for key in ["panel-changes", "panel-terminal", "panel-pr", "layout-edit-bar", "split-code-7-handle"] {
            assert!(tree.find(key).is_none(), "{key} has no place in a compact pane");
        }
        harness.assert_accessible();
    }
}
