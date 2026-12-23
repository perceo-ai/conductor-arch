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
    /// Stable through a rename: what a pin is kept by.
    pub id: WorkspaceId,
    /// The identifier, as the daemon knows it.
    pub name: String,
    pub branch: String,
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
    /// Whether the daemon lists this repository. A workspace can outlive
    /// its repository's record; it is still shown, under a group that
    /// offers nothing to do to the repository.
    pub listed: bool,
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
    let listed = input.inventory.repositories();
    let group = |name: &str, listed: bool| {
        let rows = workspace_rows(input, name, filter);
        // While filtering, a repository with no matching workspace is noise;
        // one the daemon does not list is only there for its rows.
        ((filter.is_empty() && listed) || !rows.is_empty()).then(|| RepositoryGroup {
            name: name.to_owned(),
            monogram: text::monogram(name),
            listed,
            rows,
        })
    };
    let known = listed
        .iter()
        .filter_map(|repository| group(&repository.name, true));
    known
        .chain(unlisted_repositories(input).filter_map(|name| group(name, false)))
        .collect()
}

/// Repositories that still have a workspace in the sidebar but no record of
/// their own, in the order their workspaces appear. Their rows stay
/// reachable, and keep their place in next/previous and the numbered slots.
fn unlisted_repositories<'a>(input: SidebarInput<'a>) -> impl Iterator<Item = &'a str> {
    let listed = input.inventory.repositories();
    let mut seen = BTreeSet::new();
    input
        .inventory
        .workspaces()
        .iter()
        .filter(|facts| Lifecycle::in_sidebar(facts.lifecycle))
        .map(|facts| facts.repository.as_str())
        .filter(move |name| {
            !listed.iter().any(|repository| repository.name == *name) && seen.insert(*name)
        })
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
            id: facts.id,
            name: facts.name.clone(),
            branch: facts.branch.clone(),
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
mod tests;
