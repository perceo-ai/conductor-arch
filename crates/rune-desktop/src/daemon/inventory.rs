//! Reading the inventory: the lists the sidebar and most screens show.

use archductor_core::archcar::protocol::{
    ArchcarRepositorySummary, ArchcarRequest, ArchcarResponse, ArchcarWorkspaceSummary,
};
use archductor_core::archductors::Archductor;
use archductor_core::settings::{ViewSettings, repository_settings_from_toml};

use super::error::DaemonError;
use super::identity::DaemonId;
use super::transport::Transport;
use crate::expect_response;

/// One consistent read of everything the shell shows.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub repositories: Vec<ArchcarRepositorySummary>,
    pub workspaces: Vec<ArchcarWorkspaceSummary>,
    pub archductors: Vec<Archductor>,
    /// The daemon's own id for itself, stable for the life of its data.
    /// `None` from a daemon too old to report one.
    pub daemon_self_id: Option<String>,
    /// The saved look (mode, accent, density). `None` when the daemon could
    /// not provide it; the current look is kept.
    pub view: Option<ViewSettings>,
}

/// Read the inventory. Blocking: call it through `Daemon::run`.
///
/// # Errors
/// The first list that cannot be read. The saved look is optional and never
/// fails the read.
pub fn read(transport: &dyn Transport) -> Result<Snapshot, DaemonError> {
    let (repositories, daemon_self_id) = expect_response!(
        transport.send(ArchcarRequest::ListRepositories)?,
        ArchcarResponse::Repositories { repositories, daemon_self_id } => (repositories, daemon_self_id)
    )?;
    let workspaces = expect_response!(
        transport.send(ArchcarRequest::ListWorkspaces)?,
        ArchcarResponse::Workspaces { workspaces } => workspaces
    )?;
    let archductors = expect_response!(
        transport.send(ArchcarRequest::ListArchductors {})?,
        ArchcarResponse::Archductors { archductors } => archductors
    )?;
    Ok(Snapshot {
        repositories,
        workspaces,
        archductors,
        daemon_self_id,
        view: read_view(transport),
    })
}

/// The look as the person saved it on this computer. The look belongs to the
/// screen in front of the person, so connecting to another machine does not
/// repaint the app with that machine's choices.
///
/// This reads the settings *source*, not the effective settings: core fills
/// unset fields with defaults no surface draws (see `docs/rune/CLEANUP.md`),
/// and an unset accent must mean Champagne.
fn read_view(transport: &dyn Transport) -> Option<ViewSettings> {
    let request = ArchcarRequest::GetSettingsSource {
        repository: None,
        layer: None,
    };
    let response = if look_is_on(transport) {
        transport.send(request)
    } else {
        transport.pinned(&LOOK_OWNER).ok()?.send(request)
    }
    .ok()?;
    let toml =
        expect_response!(response, ArchcarResponse::SettingsSource { toml, .. } => toml).ok()?;
    let settings = repository_settings_from_toml(&toml).ok()?;
    Some(settings.customization.view)
}

/// The daemon whose saved look the app draws. An owner decision (PARITY 3.5,
/// decision 8), kept in this one place: to follow the connected machine
/// instead, make [`look_is_on`] answer `true`.
const LOOK_OWNER: DaemonId = DaemonId::Local;

/// Whether the selected daemon is already the one that owns the look.
fn look_is_on(transport: &dyn Transport) -> bool {
    transport.identity() == LOOK_OWNER
}

#[cfg(test)]
mod tests;
