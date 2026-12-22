//! The daemon's inventory as this client last read it: repositories,
//! workspaces and Archductors. The daemon is the source of truth; this is a
//! cache that is replaced whole whenever the daemon says it changed.

use archductor_core::archcar::protocol::{ArchcarRepositorySummary, ArchcarWorkspaceSummary};
use archductor_core::archductors::{Archductor, ArchductorTarget};

use crate::domain::WorkspaceFacts;

/// Whether a list has been read from the daemon yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Load {
    /// Nothing has arrived. Not the same as an empty list.
    #[default]
    Pending,
    Ready,
    /// The last read failed; any earlier data is kept.
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct Inventory {
    load: Load,
    repositories: Vec<ArchcarRepositorySummary>,
    workspaces: Vec<ArchcarWorkspaceSummary>,
    facts: Vec<WorkspaceFacts>,
    archductors: Vec<Archductor>,
}

impl Inventory {
    #[must_use]
    pub const fn load(&self) -> &Load {
        &self.load
    }

    /// Repositories in the daemon's order, which is the sidebar's order.
    #[must_use]
    pub fn repositories(&self) -> &[ArchcarRepositorySummary] {
        &self.repositories
    }

    /// Workspaces in the daemon's order, typed.
    #[must_use]
    pub fn workspaces(&self) -> &[WorkspaceFacts] {
        &self.facts
    }

    /// The daemon's own record for a workspace, for fields the typed facts
    /// leave out (path, base ref, pull request URL).
    #[must_use]
    pub fn workspace_summary(&self, name: &str) -> Option<&ArchcarWorkspaceSummary> {
        self.workspaces
            .iter()
            .find(|workspace| workspace.name == name)
    }

    #[must_use]
    pub fn workspace(&self, name: &str) -> Option<&WorkspaceFacts> {
        self.facts.iter().find(|workspace| workspace.name == name)
    }

    #[must_use]
    pub fn archductors(&self) -> &[Archductor] {
        &self.archductors
    }

    #[must_use]
    pub fn archductor(&self, id: i64) -> Option<&Archductor> {
        self.archductors
            .iter()
            .find(|archductor| archductor.id == id)
    }

    /// Whether anything an Archductor watches is waiting on a person.
    #[must_use]
    pub fn archductor_needs_input(&self, archductor: &Archductor) -> bool {
        archductor.targets.iter().any(|target| match target {
            ArchductorTarget::Workspace { workspace } => self
                .workspace(workspace)
                .is_some_and(|facts| facts.awaiting_input),
            // Per-chat state arrives with the chat screens' interaction store.
            ArchductorTarget::Chat { .. } => false,
        })
    }

    pub fn set_repositories(&mut self, repositories: Vec<ArchcarRepositorySummary>) {
        self.repositories = repositories;
        self.load = Load::Ready;
    }

    pub fn set_workspaces(&mut self, workspaces: Vec<ArchcarWorkspaceSummary>) {
        self.facts = workspaces
            .iter()
            .map(WorkspaceFacts::from_summary)
            .collect();
        self.workspaces = workspaces;
        self.load = Load::Ready;
    }

    pub fn set_archductors(&mut self, archductors: Vec<Archductor>) {
        self.archductors = archductors;
    }

    /// Record a failed read. Earlier data stays on screen.
    pub fn fail(&mut self, reason: String) {
        self.load = Load::Failed(reason);
    }

    /// Follow a rename the daemon announced, ahead of the next full read.
    pub fn rename_workspace(&mut self, old_name: &str, new_name: &str) {
        for workspace in &mut self.workspaces {
            if workspace.name == old_name {
                new_name.clone_into(&mut workspace.name);
            }
        }
        for facts in &mut self.facts {
            if facts.name == old_name {
                new_name.clone_into(&mut facts.name);
            }
        }
    }
}
