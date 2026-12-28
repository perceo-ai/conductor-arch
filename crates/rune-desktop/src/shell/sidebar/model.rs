//! What the sidebar shows, computed from state with no rendering involved.
//! The view in `view.rs` draws exactly this, so the logic is tested here
//! without a window.

use std::collections::BTreeSet;

use crate::domain::chat::AskKind;
use crate::domain::{Activity, GitState, Lifecycle, WorkspaceFacts, WorkspaceId, text};
use crate::settings::{DaemonView, SectionId};
use crate::state::AppState;
use crate::state::inventory::{Inventory, List, Load};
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
    /// What the agent that waits wants, when the service says.
    pub waiting: Option<AskKind>,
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

/// A section the person made, with the workspaces they filed in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionGroup {
    pub id: SectionId,
    pub name: String,
    pub rows: Vec<WorkspaceRow>,
}

/// Why a list has no rows to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// The daemon has not answered yet.
    Loading,
    /// The daemon has none.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarModel {
    pub archductors: Vec<ArchductorRow>,
    pub archductors_empty: Option<Empty>,
    /// The person's own sections, above the repositories.
    pub sections: Vec<SectionGroup>,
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
    /// Pins, sections and order, as this device remembers them.
    pub view: &'a DaemonView,
}

impl<'a> SidebarInput<'a> {
    #[must_use]
    pub fn of(app: &'a AppState) -> Self {
        Self {
            inventory: &app.inventory,
            route: app.nav.current(),
            view: app.prefs.view(&app.daemon.identity()),
        }
    }
}

impl SidebarModel {
    #[must_use]
    pub fn build(input: SidebarInput<'_>) -> Self {
        let archductors = archductor_rows(input);
        let sections = section_groups(input);
        let groups = repository_groups(input);
        // Each section waits for its own lists, not for the others: one
        // that has answered with nothing has nothing, whatever is still
        // out. A list that failed before it ever arrived is not loading
        // either, once every other list has answered.
        let pending = *input.inventory.load() == Load::Pending;
        let loading =
            |lists: &[List]| pending && lists.iter().any(|list| !input.inventory.has(*list));
        let archductors_loading = loading(&[List::Archductors]);
        // The groups are the listed repositories and those only the
        // workspaces name.
        let workspaces_loading = loading(&[List::Repositories, List::Workspaces]);
        let archductors_empty = archductors
            .is_empty()
            .then(|| empty_reason(archductors_loading));
        let nothing = groups.is_empty() && sections.iter().all(|section| section.rows.is_empty());
        let workspaces_empty = nothing.then(|| empty_reason(workspaces_loading));
        Self {
            archductors,
            archductors_empty,
            sections,
            groups,
            workspaces_empty,
        }
    }

    /// Workspace names top to bottom as drawn, for next/previous and the
    /// numbered shortcuts.
    pub fn workspace_order(&self) -> impl Iterator<Item = &str> {
        self.rows().map(|row| row.name.as_str())
    }

    /// Every workspace row, top to bottom as drawn.
    pub fn rows(&self) -> impl Iterator<Item = &WorkspaceRow> {
        let sections = self.sections.iter().flat_map(|section| &section.rows);
        sections.chain(self.groups.iter().flat_map(|group| &group.rows))
    }

    /// The rows that share a group with `workspace`, itself included.
    #[must_use]
    pub fn group_of(&self, workspace: WorkspaceId) -> &[WorkspaceRow] {
        let sections = self.sections.iter().map(|section| &section.rows);
        sections
            .chain(self.groups.iter().map(|group| &group.rows))
            .find(|rows| rows.iter().any(|row| row.id == workspace))
            .map_or(&[], Vec::as_slice)
    }
}

const fn empty_reason(loading: bool) -> Empty {
    if loading { Empty::Loading } else { Empty::None }
}

fn archductor_rows(input: SidebarInput<'_>) -> Vec<ArchductorRow> {
    input
        .inventory
        .archductors()
        .iter()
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

fn section_groups(input: SidebarInput<'_>) -> Vec<SectionGroup> {
    let sections = input.view.sections.iter();
    sections
        .map(|section| SectionGroup {
            id: section.id,
            name: section.name.clone(),
            rows: workspace_rows(input, |facts| {
                input.view.section_of(facts.id) == Some(section.id)
            }),
        })
        .collect()
}

fn repository_groups(input: SidebarInput<'_>) -> Vec<RepositoryGroup> {
    let listed = input.inventory.repositories();
    let group = |name: &str, listed: bool| {
        let rows = workspace_rows(input, |facts| {
            facts.repository == name && input.view.section_of(facts.id).is_none()
        });
        // A repository the daemon does not list is only there for its rows.
        (listed || !rows.is_empty()).then(|| RepositoryGroup {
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
fn unlisted_repositories(input: SidebarInput<'_>) -> impl Iterator<Item = &str> {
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

/// The rows of one group: the listed workspaces that `belong` to it.
fn workspace_rows(
    input: SidebarInput<'_>,
    belong: impl Fn(&WorkspaceFacts) -> bool,
) -> Vec<WorkspaceRow> {
    let listed = |facts: &&WorkspaceFacts| Lifecycle::in_sidebar(facts.lifecycle) && belong(facts);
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
            pinned: input.view.pinned_workspaces.contains(&facts.id),
            awaiting_input: facts.awaiting_input,
            waiting: facts.waiting.map(|waiting| waiting.kind),
            activity: facts.activity,
            additions: facts.additions,
            deletions: facts.deletions,
            selected: input.route
                == &Route::Workspace {
                    name: facts.name.clone(),
                },
        })
        .collect();
    // Pinned first, then as the person dragged them, otherwise the daemon's
    // order. Stable, so the list does not reshuffle while an agent updates a
    // row.
    rows.sort_by_key(|row| (!row.pinned, input.view.place_of(row.id)));
    rows
}

#[cfg(test)]
mod tests;
