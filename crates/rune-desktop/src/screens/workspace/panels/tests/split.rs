//! Panels in a split: the pane without focus reads and re-reads its own
//! workspace's panels the way the focused one does.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::{Store, asked, open};
use crate::domain::{LayoutPresetId, WorkspaceId};
use crate::screens::workspace::panels::{self, Panel};
use crate::screens::workspace::workbench::model::{Layout, PanelId, Preset, presets};
use crate::screens::workspace::{self, update};
use crate::settings::SplitDirection;
use crate::testing::{Harness, fixtures};

const BARE: &str = "custom-split-timeline";

fn timeline_for_first(request: &ArchcarRequest) -> bool {
    matches!(request, ArchcarRequest::ListWorkspaceTimeline { workspace } if workspace == fixtures::FIRST_WORKSPACE)
}

/// The first workspace in the pane without focus, the second beside it
/// with focus. The first then takes `layout`, saved as a preset. Returns
/// the first's id: a pane's key names its workspace's id, not its place.
fn split_with_first_on(layout: Layout) -> (Harness, WorkspaceId) {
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
    harness.change(|app| {
        app.screens.workspace.workbench.presets.push(Preset {
            id: LayoutPresetId(BARE.to_owned()),
            name: "Custom".to_owned(),
            builtin: false,
            layout,
        });
        let daemon = app.daemon.identity();
        app.prefs.view_mut(&daemon).layout_presets.insert(first, LayoutPresetId(BARE.to_owned()));
        // What the screen's tick does each frame.
        panels::sync(app);
    });
    (harness, first)
}

/// [`split_with_first_on`] a layout with no chat and the Timeline on show,
/// so the first's pane draws the Timeline while unfocused.
fn split_with_bare_first() -> Harness {
    let mut layout = presets::code_layout();
    assert!(layout.remove_panel(PanelId::Chat));
    assert!(layout.add_panel(PanelId::Timeline, None));
    layout.activate_panel(PanelId::Timeline);
    let (harness, first) = split_with_first_on(layout);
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

#[test]
fn a_pane_without_focus_reads_only_the_group_holding_its_chat() {
    // The Timeline beside the chat, in a group of its own: the pane without
    // focus draws only the chat's group, so the Timeline is not on show.
    let mut layout = presets::code_layout();
    let beside = layout.leaf_of(PanelId::Summary).expect("the inspector").id.clone();
    assert!(layout.add_panel(PanelId::Timeline, Some(&beside)));
    layout.activate_panel(PanelId::Timeline);
    let chat = layout.leaf_of(PanelId::Chat).map(|leaf| leaf.id.clone());
    assert_ne!(chat, Some(beside), "the Timeline does not share the chat's group");
    let (mut harness, first) = split_with_first_on(layout);
    let tree = harness.tree();
    let pane = tree
        .find(&format!("pane-workbench-{}", first.0))
        .expect("the pane without focus");
    assert!(pane.find("panel-chat").is_some(), "the unfocused pane draws its chat");
    assert!(pane.find("panel-timeline").is_none(), "and nothing beside it");

    assert_eq!(asked(&harness, timeline_for_first), 0, "a panel nobody sees is not read");
    let shown = &harness.state().screens.workspace.panels.of(fixtures::FIRST_WORKSPACE).shown;
    assert!(shown.is_empty(), "nothing of the first's is on show: {shown:?}");
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
    });
    harness.dispatch(crate::update::Msg::Resync);
    assert_eq!(asked(&harness, timeline_for_first), 0, "nor re-read on its news");
}

#[test]
fn a_pane_without_focus_is_read_again_when_the_screen_comes_back() {
    let mut harness = split_with_bare_first();
    harness.dispatch(crate::update::Msg::Navigate(crate::state::Route::Settings));
    let away = asked(&harness, timeline_for_first);
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
    });
    assert_eq!(asked(&harness, timeline_for_first), away, "not while the screen is away");
    harness.dispatch(crate::update::Msg::Back);
    assert_eq!(harness.state().nav.workspace(), Some(fixtures::SECOND_WORKSPACE));
    assert!(update::layout(harness.state()).workspaces.len() > 1, "the split came back");
    assert_eq!(
        asked(&harness, timeline_for_first),
        away + 1,
        "the pane without focus may be out of date too"
    );
}

#[test]
fn a_read_from_before_leaving_does_not_replace_the_one_made_on_return() {
    let mut harness = split_with_bare_first();
    let now = Store::busy().timeline;
    assert!(now.len() > 1, "the busy store has a timeline to cut short");
    // Whichever Timeline read is answered first sees the workspace as it is
    // now; one answered after it carries what was there before.
    let answered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&answered);
    harness.daemon.respond(move |request| {
        if !timeline_for_first(request) {
            return None;
        }
        let mut events = now.clone();
        if count.fetch_add(1, Ordering::SeqCst) > 0 {
            events.truncate(1);
        }
        Some(ArchcarResponse::WorkspaceTimeline {
            workspace: fixtures::FIRST_WORKSPACE.to_owned(),
            events,
        })
    });
    let daemon = harness.state().daemon.clone();
    daemon.park();
    // The unfocused pane's Timeline starts a read, and the person opens
    // Settings before it answers.
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
    });
    harness.dispatch(crate::update::Msg::Navigate(crate::state::Route::Settings));
    harness.dispatch(crate::update::Msg::Back);
    // Newest first: the read made on return lands before the earlier one.
    while daemon.release_newest() {
        harness.settle();
    }
    assert_eq!(answered.load(Ordering::SeqCst), 2, "one read before leaving, one on return");
    let panels = harness.state().screens.workspace.panels.of(fixtures::FIRST_WORKSPACE);
    let events = panels.timeline.events.value().expect("the Timeline has its events");
    assert_eq!(events.len(), Store::busy().timeline.len(), "the read made on return stays");
}
