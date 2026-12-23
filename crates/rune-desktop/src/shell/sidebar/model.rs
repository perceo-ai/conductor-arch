//! What the sidebar shows, computed from state with no rendering involved.
//! The view in `view.rs` draws exactly this, so the logic is tested here
//! without a window.

use std::collections::BTreeSet;

use crate::domain::{Activity, GitState, Lifecycle, WorkspaceFacts, WorkspaceId, fuzzy, text};
use crate::state::inventory::{Inventory, Load};
use crate::state::nav::Route;

/// What an Archductor's watch badge says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    Paused,
    Nothing,
    Targets(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchductorRow {
    pub id: i64,
    pub name: String,
    pub watch: Watch,
    pub needs_input: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRow {
    /// The identifier, as the daemon knows it.
    pub name: String,
    /// The display form of `name`.
    pub title: String,
    pub git: GitState,
    pub pinned: bool,
    pub awaiting_input: bool,
    pub activity: Option<Activity>,
    pub additions: usize,
    pub deletions: usize,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryGroup {
    pub name: String,
    pub monogram: String,
    pub rows: Vec<WorkspaceRow>,
}

/// Why a list has no rows to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// The daemon has not answered yet.
    Loading,
    /// The daemon has none.
    None,
    /// There are some, but the filter hides them all.
    Filtered,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarModel {
    pub archductors: Vec<ArchductorRow>,
    pub archductors_empty: Option<Empty>,
    /// One group per repository, including repositories with no workspaces,
    /// so a new repository appears before its first workspace does.
    pub groups: Vec<RepositoryGroup>,
    pub workspaces_empty: Option<Empty>,
}

/// The inputs the sidebar reads. Borrowed, so building a model copies only
/// what it shows.
#[derive(Debug, Clone, Copy)]
pub struct SidebarInput<'a> {
    pub inventory: &'a Inventory,
    pub route: &'a Route,
    pub filter: &'a str,
    pub pinned: &'a BTreeSet<WorkspaceId>,
}

impl SidebarModel {
    #[must_use]
    pub fn build(input: SidebarInput<'_>) -> Self {
        let filter = input.filter.trim();
        let archductors = archductor_rows(input, filter);
        let groups = repository_groups(input, filter);
        let loading = *input.inventory.load() == Load::Pending;
        let archductors_empty = archductors
            .is_empty()
            .then(|| empty_reason(loading, input.inventory.archductors().is_empty()));
        let workspaces_empty = groups
            .is_empty()
            .then(|| empty_reason(loading, input.inventory.repositories().is_empty()));
        Self {
            archductors,
            archductors_empty,
            groups,
            workspaces_empty,
        }
    }

    /// Workspace names top to bottom as drawn, for next/previous and the
    /// numbered shortcuts.
    pub fn workspace_order(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .flat_map(|group| group.rows.iter().map(|row| row.name.as_str()))
    }
}

const fn empty_reason(loading: bool, source_is_empty: bool) -> Empty {
    if loading {
        Empty::Loading
    } else if source_is_empty {
        Empty::None
    } else {
        Empty::Filtered
    }
}

fn archductor_rows(input: SidebarInput<'_>, filter: &str) -> Vec<ArchductorRow> {
    input
        .inventory
        .archductors()
        .iter()
        .filter(|archductor| fuzzy::matches(filter, &archductor.name))
        .map(|archductor| ArchductorRow {
            id: archductor.id,
            name: archductor.name.clone(),
            watch: if archductor.watch_paused {
                Watch::Paused
            } else if archductor.targets.is_empty() {
                Watch::Nothing
            } else {
                Watch::Targets(archductor.targets.len())
            },
            needs_input: input.inventory.archductor_needs_input(archductor),
            selected: *input.route == Route::Archductor { id: archductor.id },
        })
        .collect()
}

fn repository_groups(input: SidebarInput<'_>, filter: &str) -> Vec<RepositoryGroup> {
    input
        .inventory
        .repositories()
        .iter()
        .filter_map(|repository| {
            let rows = workspace_rows(input, &repository.name, filter);
            // While filtering, a repository with no matching workspace is noise.
            (filter.is_empty() || !rows.is_empty()).then(|| RepositoryGroup {
                name: repository.name.clone(),
                monogram: text::monogram(&repository.name),
                rows,
            })
        })
        .collect()
}

fn workspace_rows(input: SidebarInput<'_>, repository: &str, filter: &str) -> Vec<WorkspaceRow> {
    let listed = |facts: &&WorkspaceFacts| {
        facts.repository == repository
            && Lifecycle::in_sidebar(facts.lifecycle)
            && (fuzzy::matches(filter, &facts.name) || fuzzy::matches(filter, &facts.branch))
    };
    let mut rows: Vec<WorkspaceRow> = input
        .inventory
        .workspaces()
        .iter()
        .filter(listed)
        .map(|facts| WorkspaceRow {
            name: facts.name.clone(),
            title: text::workspace_title(&facts.name),
            git: GitState::of(facts),
            pinned: input.pinned.contains(&facts.id),
            awaiting_input: facts.awaiting_input,
            activity: facts.activity,
            additions: facts.additions,
            deletions: facts.deletions,
            selected: input.route
                == &Route::Workspace {
                    name: facts.name.clone(),
                },
        })
        .collect();
    // Pinned first, otherwise the daemon's order. Stable, so the list does
    // not reshuffle while an agent updates a row.
    rows.sort_by_key(|row| !row.pinned);
    rows
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Empty, SidebarInput, SidebarModel, Watch};
    use crate::state::inventory::Inventory;
    use crate::state::nav::Route;
    use crate::testing::fixtures;

    fn loaded() -> Inventory {
        let fixture = fixtures::inventory();
        let mut inventory = Inventory::default();
        inventory.set_repositories(fixture.repositories);
        inventory.set_workspaces(fixture.workspaces);
        inventory.set_archductors(fixture.archductors);
        inventory
    }

    fn build(inventory: &Inventory, route: &Route, filter: &str, pinned: &[&str]) -> SidebarModel {
        let pinned: BTreeSet<_> = pinned
            .iter()
            .filter_map(|name| inventory.workspace(name))
            .map(|facts| facts.id)
            .collect();
        SidebarModel::build(SidebarInput {
            inventory,
            route,
            filter,
            pinned: &pinned,
        })
    }

    #[test]
    fn nothing_loaded_yet_is_loading_not_empty() {
        let model = build(&Inventory::default(), &Route::Dashboard, "", &[]);
        assert_eq!(model.workspaces_empty, Some(Empty::Loading));
        assert_eq!(model.archductors_empty, Some(Empty::Loading));
    }

    #[test]
    fn groups_follow_the_daemon_order_and_skip_archived() {
        let inventory = loaded();
        let model = build(&inventory, &Route::Dashboard, "", &[]);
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
        let model = build(&inventory, &Route::Dashboard, "", &["fix-flaky-sync"]);
        let first = model
            .groups
            .first()
            .and_then(|group| group.rows.first())
            .unwrap();
        assert_eq!(first.name, "fix-flaky-sync");
        assert!(first.pinned);
    }

    #[test]
    fn the_filter_matches_names_and_branches_and_drops_empty_groups() {
        let inventory = loaded();
        let model = build(&inventory, &Route::Dashboard, "  copy ", &[]);
        assert_eq!(model.groups.len(), 1);
        assert_eq!(
            model.workspace_order().collect::<Vec<_>>(),
            ["checkout-copy"]
        );
        assert_eq!(model.archductors_empty, Some(Empty::Filtered));

        let none = build(&inventory, &Route::Dashboard, "zzzz", &[]);
        assert_eq!(none.workspaces_empty, Some(Empty::Filtered));
    }

    #[test]
    fn rows_carry_selection_and_watch_state() {
        let inventory = loaded();
        let route = Route::Archductor { id: 2 };
        let model = build(&inventory, &route, "", &[]);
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
        let model = build(&inventory, &Route::Dashboard, "", &[]);
        assert_eq!(model.workspaces_empty, Some(Empty::None));
        assert_eq!(model.archductors_empty, Some(Empty::None));
    }
}
