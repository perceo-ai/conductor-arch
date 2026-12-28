//! The daemon's inventory as this client last read it: repositories,
//! workspaces and Archductors. The daemon is the source of truth; this is a
//! cache that is replaced whole whenever the daemon says it changed.

use std::sync::Arc;

use archductor_core::archcar::protocol::{ArchcarRepositorySummary, ArchcarWorkspaceSummary};
use archductor_core::archductors::{Archductor, ArchductorTarget, watched};

use crate::domain::pull_request::PullRequestLinks;
use crate::domain::{Lifecycle, WorkspaceFacts};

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

/// One of the inventory's lists. Each is a request of its own, so each
/// arrives, and can fail, on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Workspaces,
    Repositories,
    Archductors,
}

impl List {
    pub const ALL: [Self; 3] = [Self::Workspaces, Self::Repositories, Self::Archductors];
}

#[derive(Debug, Clone, Default)]
pub struct Inventory {
    /// The three lists taken as one: pending until every one has arrived,
    /// failed while the last read of any of them failed.
    load: Load,
    /// The lists that have arrived at least once.
    listed: Vec<List>,
    /// Why the last read of a list failed, for each that did.
    failures: Vec<(List, String)>,
    repositories: Vec<ArchcarRepositorySummary>,
    workspaces: Vec<ArchcarWorkspaceSummary>,
    facts: Vec<WorkspaceFacts>,
    pull_requests: Arc<PullRequestLinks>,
    archductors: Vec<Archductor>,
    /// Workspaces the person archived that the daemon still lists as open:
    /// it is on its way, and the lists here do not wait for it.
    put_away: Vec<String>,
}

impl Inventory {
    /// The inventory as a whole. A screen that needs one list asks
    /// [`has`](Self::has) for it and does not wait for the others.
    #[must_use]
    pub const fn load(&self) -> &Load {
        &self.load
    }

    /// Whether `list` has arrived at least once. Until then its being empty
    /// says nothing.
    #[must_use]
    pub fn has(&self, list: List) -> bool {
        self.listed.contains(&list)
    }

    /// Why workspaces cannot be shown: the list has never arrived and its
    /// last read failed.
    #[must_use]
    pub fn workspaces_unreadable(&self) -> Option<&str> {
        if self.has(List::Workspaces) {
            return None;
        }
        let mut failures = self.failures.iter();
        failures.find_map(|(list, reason)| (*list == List::Workspaces).then_some(reason.as_str()))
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

    /// The pull requests of the workspaces, by address.
    #[must_use]
    pub const fn pull_requests(&self) -> &Arc<PullRequestLinks> {
        &self.pull_requests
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

    /// Whether an Archductor has chat `thread_id` of `workspace` among its
    /// targets. This list does not say whether it is running at the moment.
    #[must_use]
    pub fn watched(&self, workspace: &str, thread_id: i64) -> bool {
        watched(&self.archductors, workspace, thread_id)
    }

    /// Whether an Archductor asked for a decision, or anything it watches is
    /// waiting on a person.
    #[must_use]
    pub fn archductor_needs_input(&self, archductor: &Archductor) -> bool {
        !archductor.decisions.is_empty()
            || archductor.targets.iter().any(|target| match target {
                ArchductorTarget::Workspace { workspace } => self
                    .workspace(workspace)
                    .is_some_and(|facts| facts.awaiting_input),
                // Per-chat state arrives with the chat screens' interaction store.
                ArchductorTarget::Chat { .. } => false,
            })
    }

    pub fn set_repositories(&mut self, repositories: Vec<ArchcarRepositorySummary>) {
        self.repositories = repositories;
        self.arrived(List::Repositories);
    }

    pub fn set_workspaces(&mut self, workspaces: Vec<ArchcarWorkspaceSummary>) {
        self.facts = workspaces
            .iter()
            .map(WorkspaceFacts::from_summary)
            .collect();
        self.pull_requests = Arc::new(PullRequestLinks::of(&workspaces));
        self.workspaces = workspaces;
        let facts = &mut self.facts;
        self.put_away.retain(|name| {
            let open = facts
                .iter_mut()
                .find(|facts| facts.name == *name && facts.lifecycle.in_sidebar());
            open.map(|facts| facts.lifecycle = Lifecycle::Archived)
                .is_some()
        });
        self.arrived(List::Workspaces);
    }

    /// Show `name` as archived ahead of the daemon.
    pub fn put_away(&mut self, name: &str) {
        if let Some(facts) = self.facts.iter_mut().find(|facts| facts.name == name) {
            facts.lifecycle = Lifecycle::Archived;
            self.put_away.push(name.to_owned());
        }
    }

    /// Whether the daemon has yet to say that `name`, archived here, is.
    #[must_use]
    pub fn archiving(&self, name: &str) -> bool {
        self.put_away.iter().any(|away| away == name)
    }

    /// Show `name` as open: archiving it failed, or was undone.
    pub fn bring_back(&mut self, name: &str) {
        self.put_away.retain(|away| away != name);
        if let Some(facts) = self.facts.iter_mut().find(|facts| facts.name == name) {
            facts.lifecycle = Lifecycle::Active;
        }
    }

    /// Say how many agents are at work in each workspace: `at_work` is asked
    /// by name. The workspace list counts the sessions that are alive, not
    /// the ones mid-turn, so this is told apart from it, after each read
    /// of the list and whenever a session starts or ends a turn. Never
    /// more than the list counts alive: a session it no longer counts is
    /// gone, whatever was last heard of it.
    pub fn set_agents_at_work(&mut self, at_work: impl Fn(&str) -> usize) {
        for facts in &mut self.facts {
            if let Some(activity) = &mut facts.activity {
                activity.agents_at_work = at_work(&facts.name).min(activity.agent_sessions);
            }
        }
    }

    pub fn set_archductors(&mut self, archductors: Vec<Archductor>) {
        self.archductors = archductors;
        self.arrived(List::Archductors);
    }

    /// Record a failed read of `list`. Earlier data stays on screen.
    pub fn fail(&mut self, list: List, reason: String) {
        self.failures.retain(|(failed, _)| *failed != list);
        self.failures.push((list, reason));
        self.settle();
    }

    fn arrived(&mut self, list: List) {
        if !self.has(list) {
            self.listed.push(list);
        }
        self.failures.retain(|(failed, _)| *failed != list);
        self.settle();
    }

    /// Work out [`load`](Self::load) from what has arrived and what failed.
    fn settle(&mut self) {
        // A list that has neither arrived nor failed is still on its way.
        // Until every one has answered, another's failure does not make
        // "nothing here" a fact.
        let failed = |list: List| self.failures.iter().any(|(failed, _)| *failed == list);
        let waiting = List::ALL
            .iter()
            .any(|list| !self.has(*list) && !failed(*list));
        self.load = if waiting {
            Load::Pending
        } else if let Some((_, reason)) = self.failures.first() {
            Load::Failed(reason.clone())
        } else {
            Load::Ready
        };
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
