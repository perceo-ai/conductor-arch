//! The sidebar, driven through the harness against the fake daemon.

mod actions;
mod lists;
mod looks;
mod machines;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use crate::testing::{FakeDaemon, Harness, fixtures};

/// A daemon on the fixtures that agrees to whatever the sidebar's menus ask.
fn agreeable() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| {
        matches!(
            request,
            ArchcarRequest::RenameWorkspace { .. }
                | ArchcarRequest::DuplicateWorkspace { .. }
                | ArchcarRequest::ArchiveWorkspace { .. }
                | ArchcarRequest::RestoreWorkspace { .. }
                | ArchcarRequest::DeleteWorkspace { .. }
                | ArchcarRequest::RemoveRepository { .. }
                | ArchcarRequest::RenameArchductor { .. }
                | ArchcarRequest::DeleteArchductor { .. }
                | ArchcarRequest::SetArchductorWatchPaused { .. }
        )
        .then_some(ArchcarResponse::Ack)
    });
    daemon
}

/// The workspace rows under a repository, top to bottom, by key.
fn rows_of(harness: &Harness, repository: &str) -> Vec<String> {
    let tree = harness.tree();
    let group = tree
        .find(&format!("repository-{repository}"))
        .unwrap_or_else(|| panic!("no group for {repository}"));
    group
        .walk()
        .filter_map(|node| node.key.clone())
        .filter(|key| key.starts_with("workspace-"))
        .collect()
}

/// What the sidebar asked the daemon to change, leaving out the reads.
fn changes(harness: &Harness) -> Vec<ArchcarRequest> {
    harness
        .daemon
        .requests()
        .into_iter()
        .filter(|request| {
            !matches!(
                request,
                ArchcarRequest::ListRepositories
                    | ArchcarRequest::ListWorkspaces
                    | ArchcarRequest::ListArchductors {}
                    | ArchcarRequest::GetSettingsSource { .. }
            )
        })
        .collect()
}
