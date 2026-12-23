//! Panels in a split: the pane without focus reads and re-reads its own
//! workspace's panels the way the focused one does.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};

use super::{Store, asked, open};
use crate::domain::LayoutPresetId;
use crate::screens::workspace::panels::{self, Panel};
use crate::screens::workspace::workbench::model::{PanelId, Preset, presets};
use crate::screens::workspace::{self, update};
use crate::settings::SplitDirection;
use crate::testing::{Harness, fixtures};

const BARE: &str = "custom-bare-timeline";

fn timeline_for_first(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListWorkspaceTimeline { workspace } if workspace == fixtures::FIRST_WORKSPACE)
}

/// The first workspace in the pane without focus, the second beside it
/// with focus. The first then takes a layout with no chat and the Timeline
/// on show, so its pane draws the Timeline while unfocused. A pane's key
/// names its workspace's id, not its place.
fn split_with_bare_first() -> Harness {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    harness.change(|app| {
        let (name, direction) = (fixtures::SECOND_WORKSPACE.to_owned(), SplitDirection::Right);
        workspace::update(app, workspace::Msg::OpenInSplit { name, direction });
    });
    let panes = update::layout(harness.state()).clone();
    let first = harness.state().inventory.workspace(fixtures::FIRST_WORKSPACE).expect("first").id;
    let unfocused = panes.workspaces.iter().position(|id| *id == first).expect("first is in a pane");
    assert_ne!(unfocused, panes.focused, "the first workspace lost focus to the split");
    assert_eq!(harness.state().nav.workspace(), Some(fixtures::SECOND_WORKSPACE));
    assert!(asked(&harness, timeline_for_first) == 0, "nothing has drawn the first's Timeline yet");

    let mut layout = presets::code_layout();
    assert!(layout.remove_panel(PanelId::Chat));
    assert!(layout.add_panel(PanelId::Timeline, None));
    layout.activate_panel(PanelId::Timeline);
    harness.change(|app| {
        app.screens.workspace.workbench.presets.push(Preset {
            id: LayoutPresetId(BARE.to_owned()),
            name: "No chat".to_owned(),
            builtin: false,
            layout,
        });
        let daemon = app.daemon.identity();
        app.prefs.view_mut(&daemon).layout_presets.insert(first, LayoutPresetId(BARE.to_owned()));
        // What the screen's tick does each frame.
        panels::sync(app);
    });
    let tree = harness.tree();
    let pane = tree
        .find(&format!("pane-workbench-{}", first.0))
        .expect("the pane without focus");
    assert!(pane.find("panel-chat").is_none());
    assert!(pane.find("panel-timeline").is_some(), "the unfocused pane draws the Timeline");
    harness
}

#[test]
fn a_panel_in_the_pane_without_focus_is_read() {
    let harness = split_with_bare_first();
    assert_eq!(asked(&harness, timeline_for_first), 1, "the unfocused pane asked for its Timeline");
    let panels = harness.state().screens.workspace.panels.of(fixtures::FIRST_WORKSPACE);
    assert!(panels.shown.contains(&Panel::Timeline));
    assert!(panels.timeline.events.value().is_some(), "the Timeline is not left on Loading");
}

#[test]
fn a_panel_in_the_pane_without_focus_rereads_on_its_workspaces_news() {
    let mut harness = split_with_bare_first();
    let before = asked(&harness, timeline_for_first);
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
    });
    assert_eq!(asked(&harness, timeline_for_first), before + 1, "the unfocused pane stays live");
    harness.dispatch(crate::update::Msg::Resync);
    assert_eq!(asked(&harness, timeline_for_first), before + 2, "a gap in events re-reads it too");
}
