//! What the sidebar lists, without a window.

use super::{Empty, SidebarInput, SidebarModel, Watch};
use crate::domain::WorkspaceId;
use crate::settings::DaemonView;
use crate::state::inventory::{Inventory, List};
use crate::state::nav::Route;
use crate::testing::fixtures;
use crate::testing::fixtures::workspace;

fn loaded() -> Inventory {
    let fixture = fixtures::inventory();
    let mut inventory = Inventory::default();
    inventory.set_repositories(fixture.repositories);
    inventory.set_workspaces(fixture.workspaces);
    inventory.set_archductors(fixture.archductors);
    inventory
}

fn id(inventory: &Inventory, name: &str) -> WorkspaceId {
    inventory.workspace(name).unwrap().id
}

fn arranged(inventory: &Inventory, route: &Route, view: &DaemonView) -> SidebarModel {
    SidebarModel::build(SidebarInput {
        inventory,
        route,
        view,
    })
}

fn build(inventory: &Inventory, route: &Route, pinned: &[&str]) -> SidebarModel {
    let mut view = DaemonView::default();
    for name in pinned {
        view.toggle_pin(id(inventory, name));
    }
    arranged(inventory, route, &view)
}

#[test]
fn nothing_loaded_yet_is_loading_not_empty() {
    let model = build(&Inventory::default(), &Route::Dashboard, &[]);
    assert_eq!(model.workspaces_empty, Some(Empty::Loading));
    assert_eq!(model.archductors_empty, Some(Empty::Loading));
}

#[test]
fn groups_follow_the_daemon_order_and_skip_archived() {
    let inventory = loaded();
    let model = build(&inventory, &Route::Dashboard, &[]);
    let names: Vec<&str> = model
        .groups
        .iter()
        .map(|group| group.name.as_str())
        .collect();
    assert_eq!(names, ["conductor", "storefront"]);
    let order: Vec<&str> = model.workspace_order().collect();
    assert_eq!(
        order,
        [
            "payments-retry",
            "sidebar-polish",
            "daemon-logs",
            "fix-flaky-sync",
            "old-experiment",
            "checkout-copy",
            "payments-audit"
        ]
    );
    assert_eq!(model.workspaces_empty, None);
}

#[test]
fn pinned_workspaces_lead_their_repository() {
    let inventory = loaded();
    let model = build(&inventory, &Route::Dashboard, &["fix-flaky-sync"]);
    let first = model
        .groups
        .first()
        .and_then(|group| group.rows.first())
        .unwrap();
    assert_eq!(first.name, "fix-flaky-sync");
    assert!(first.pinned);
}

#[test]
fn rows_carry_selection_and_watch_state() {
    let inventory = loaded();
    let route = Route::Archductor { id: 2 };
    let model = build(&inventory, &route, &[]);
    let [watching, paused] = model.archductors.as_slice() else {
        panic!("two Archductors expected: {:?}", model.archductors);
    };
    assert_eq!(watching.watch, Watch::Targets(2));
    assert!(
        watching.needs_input,
        "it watches a workspace that is waiting"
    );
    assert!(!watching.selected);
    assert_eq!(paused.watch, Watch::Paused);
    assert!(paused.selected);
}

#[test]
fn an_empty_daemon_has_no_repositories_rather_than_no_matches() {
    let mut inventory = Inventory::default();
    inventory.set_repositories(Vec::new());
    inventory.set_workspaces(Vec::new());
    inventory.set_archductors(Vec::new());
    let model = build(&inventory, &Route::Dashboard, &[]);
    assert_eq!(model.workspaces_empty, Some(Empty::None));
    assert_eq!(model.archductors_empty, Some(Empty::None));
}

#[test]
fn a_workspace_whose_repository_is_not_listed_still_has_a_row() {
    let mut fixture = fixtures::inventory();
    fixture.workspaces.push(workspace(20, "stray", "forgotten"));
    let mut inventory = Inventory::default();
    inventory.set_repositories(fixture.repositories);
    inventory.set_workspaces(fixture.workspaces);
    let model = build(&inventory, &Route::Dashboard, &[]);
    let last = model.groups.last().unwrap();
    assert_eq!(last.name, "forgotten");
    assert!(
        !last.listed,
        "nothing can be done to a repository that is gone"
    );
    assert_eq!(model.workspace_order().last(), Some("stray"));
    assert!(model.groups.iter().take(2).all(|group| group.listed));
}

#[test]
fn rows_know_their_workspace_by_id() {
    let inventory = loaded();
    let model = build(&inventory, &Route::Dashboard, &[]);
    let row = model
        .groups
        .first()
        .and_then(|group| group.rows.first())
        .unwrap();
    assert_eq!(row.id, crate::domain::WorkspaceId(1));
    assert_eq!(row.branch, "work/payments-retry");
}

#[test]
fn repositories_that_answered_empty_are_none_while_the_archductors_are_still_out() {
    let mut inventory = Inventory::default();
    inventory.set_repositories(Vec::new());
    inventory.set_workspaces(Vec::new());
    let model = build(&inventory, &Route::Dashboard, &[]);
    assert_eq!(
        model.workspaces_empty,
        Some(Empty::None),
        "both lists the groups come from have answered"
    );
    assert_eq!(model.archductors_empty, Some(Empty::Loading));
}

#[test]
fn archductors_that_answered_empty_are_none_while_the_repositories_are_still_out() {
    let mut inventory = Inventory::default();
    inventory.set_archductors(Vec::new());
    let model = build(&inventory, &Route::Dashboard, &[]);
    assert_eq!(model.archductors_empty, Some(Empty::None));
    assert_eq!(model.workspaces_empty, Some(Empty::Loading));

    // The repositories alone do not settle the groups: a workspace can name
    // one they do not list.
    inventory.set_repositories(Vec::new());
    let model = build(&inventory, &Route::Dashboard, &[]);
    assert_eq!(model.workspaces_empty, Some(Empty::Loading));
}

#[test]
fn a_failed_list_does_not_make_the_one_still_out_look_empty() {
    let mut inventory = Inventory::default();
    inventory.fail(List::Archductors, "too slow".to_owned());
    inventory.set_repositories(Vec::new());
    let model = build(&inventory, &Route::Dashboard, &[]);
    assert_eq!(
        model.workspaces_empty,
        Some(Empty::Loading),
        "the workspaces have yet to answer"
    );
}

#[test]
fn a_section_takes_rows_from_any_repository_and_leads_the_list() {
    let inventory = loaded();
    let mut view = DaemonView::default();
    let section = view.add_section("Review".into());
    let filed = [
        id(&inventory, "checkout-copy"),
        id(&inventory, "daemon-logs"),
    ];
    view.file(&filed, Some(section));
    view.place(&filed, &filed, 0);
    let model = arranged(&inventory, &Route::Dashboard, &view);
    let order: Vec<&str> = model.workspace_order().collect();
    assert_eq!(
        order,
        [
            "checkout-copy",
            "daemon-logs",
            "payments-retry",
            "sidebar-polish",
            "fix-flaky-sync",
            "old-experiment",
            "payments-audit"
        ]
    );
    assert_eq!(model.group_of(filed[0]).len(), 2);
}

#[test]
fn a_dragged_order_holds_and_a_workspace_it_does_not_know_comes_first() {
    let inventory = loaded();
    let mut view = DaemonView::default();
    let known = [
        id(&inventory, "sidebar-polish"),
        id(&inventory, "payments-retry"),
        id(&inventory, "fix-flaky-sync"),
        id(&inventory, "old-experiment"),
    ];
    view.place(&known, &known, 0);
    let model = arranged(&inventory, &Route::Dashboard, &view);
    let conductor: Vec<&str> = model.groups[0]
        .rows
        .iter()
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!(
        conductor,
        [
            "daemon-logs",
            "sidebar-polish",
            "payments-retry",
            "fix-flaky-sync",
            "old-experiment"
        ]
    );
}
