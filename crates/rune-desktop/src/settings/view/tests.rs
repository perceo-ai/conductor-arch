use std::collections::BTreeSet;

use super::{DaemonView, DaemonViews, PaneLayout, Place, Sighting, SplitDirection};
use crate::daemon::DaemonId;
use crate::domain::{ChatId, LayoutPresetId, WorkspaceId};

fn ids(ids: &[i64]) -> BTreeSet<WorkspaceId> {
    ids.iter().copied().map(WorkspaceId).collect()
}

fn busy_view() -> DaemonView {
    let mut view = DaemonView::default();
    view.toggle_pin(WorkspaceId(3));
    view.toggle_pin(WorkspaceId(7));
    view.layout_presets
        .insert(WorkspaceId(3), LayoutPresetId("review".into()));
    view.last_chats.insert(WorkspaceId(3), ChatId(41));
    view.last_chats.insert(WorkspaceId(8), ChatId(52));
    view.panes = PaneLayout {
        workspaces: vec![WorkspaceId(8), WorkspaceId(3)],
        focused: 1,
        direction: SplitDirection::Down,
    };
    view
}

#[test]
fn two_daemons_do_not_share_a_pin() {
    let mut views = DaemonViews::default();
    let devbox = DaemonId::Saved("devbox".into());
    views.of_mut(&DaemonId::Local).toggle_pin(WorkspaceId(7));
    assert!(
        views
            .of(&DaemonId::Local)
            .pinned_workspaces
            .contains(&WorkspaceId(7))
    );
    assert!(views.of(&devbox).pinned_workspaces.is_empty());
    assert!(views.of(&DaemonId::EnvPinned("devbox".into())).is_empty());
}

#[test]
fn forgetting_a_workspace_takes_it_out_of_everything() {
    let mut view = busy_view();
    view.forget_workspace(WorkspaceId(8));
    assert_eq!(view.pinned_workspaces, ids(&[3, 7]));
    assert_eq!(
        view.last_chats.keys().copied().collect::<BTreeSet<_>>(),
        ids(&[3])
    );
    assert_eq!(view.panes.workspaces, [WorkspaceId(3)]);
    assert_eq!(view.panes.focused, 0, "focus stays on the pane that had it");
    assert_eq!(view.remembered(), ids(&[3, 7]));
}

#[test]
fn the_places_in_a_forgotten_workspace_go_with_it() {
    let mut view = DaemonView::default();
    let place = |workspace| Place {
        workspace,
        row: "row-1".to_owned(),
        offset: -4,
    };
    view.places.insert(ChatId(1), place(Some(WorkspaceId(8))));
    view.places.insert(ChatId(2), place(None));
    assert_eq!(view.remembered(), ids(&[8]));
    view.forget_workspace(WorkspaceId(8));
    assert_eq!(view.places.keys().copied().collect::<Vec<_>>(), [ChatId(2)]);
    assert!(!view.is_empty());
}

#[test]
fn checking_a_daemon_does_not_start_remembering_it() {
    let mut views = DaemonViews::default();
    assert!(!views.reconcile(&DaemonId::Local, &Sighting::default()));
    assert_eq!(views, DaemonViews::default());
}

#[test]
fn a_view_that_only_knows_who_its_daemon_is_is_still_empty() {
    let mut view = DaemonView::default();
    view.reconcile(&Sighting {
        instance: Some("a".into()),
        ..Sighting::default()
    });
    assert!(view.is_empty());
    assert_ne!(view, DaemonView::default());
}

#[test]
fn panes_hold_each_workspace_once_and_focus_stays_in_range() {
    let mut panes = PaneLayout {
        workspaces: vec![WorkspaceId(1), WorkspaceId(1), WorkspaceId(2)],
        focused: 9,
        direction: SplitDirection::Right,
    };
    panes.retain(|_| true);
    assert_eq!(panes.workspaces, [WorkspaceId(1), WorkspaceId(2)]);
    assert_eq!(panes.focused, 1);
    panes.retain(|_| false);
    assert_eq!(panes.focused, 0);
}

#[test]
fn views_are_written_as_a_list_that_names_each_daemon() {
    let mut views = DaemonViews::default();
    *views.of_mut(&DaemonId::Saved("devbox".into())) = busy_view();
    views.of_mut(&DaemonId::Local);
    let written = serde_json::to_value(&views).unwrap();
    assert_eq!(
        written,
        serde_json::json!([{
            "daemon": { "kind": "saved", "id": "devbox" },
            "view": {
                "pinned_workspaces": [3, 7],
                "collapsed_sections": [],
                "layout_presets": { "3": "review" },
                "last_chats": { "3": 41, "8": 52 },
                "panes": { "workspaces": [8, 3], "focused": 1, "direction": "down" },
            },
        }]),
        "a daemon with nothing remembered is not written"
    );
    let mut read: DaemonViews = serde_json::from_value(written).unwrap();
    assert_eq!(read.of(&DaemonId::Saved("devbox".into())), &busy_view());
    assert!(read.forget(&DaemonId::Saved("devbox".into())));
    assert_eq!(read, DaemonViews::default());
}
