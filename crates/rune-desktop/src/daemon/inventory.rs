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

/// Which workspaces exist. The one list a workspace pane cannot open
/// without, so it is a request of its own and never waits behind another.
/// Blocking: call it through `Daemon::run`.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn workspaces(transport: &dyn Transport) -> Result<Vec<ArchcarWorkspaceSummary>, DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::ListWorkspaces)?,
        ArchcarResponse::Workspaces { workspaces } => workspaces
    )
}

/// The repositories, and with them the daemon's own id for itself: stable
/// for the life of its data, `None` from a daemon too old to report one.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn repositories(
    transport: &dyn Transport,
) -> Result<(Vec<ArchcarRepositorySummary>, Option<String>), DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::ListRepositories)?,
        ArchcarResponse::Repositories { repositories, daemon_self_id } => (repositories, daemon_self_id)
    )
}

/// The Archductors.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn archductors(transport: &dyn Transport) -> Result<Vec<Archductor>, DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::ListArchductors {})?,
        ArchcarResponse::Archductors { archductors } => archductors
    )
}

/// The saved look (mode, accent, density). `None` when the daemon could not
/// provide it; the current look is kept. Never an error: the look is
/// optional.
#[must_use]
pub fn look(transport: &dyn Transport) -> Option<ViewSettings> {
    read_view(transport)
}

/// The look as the person saved it on this computer. The look belongs to the
/// screen in front of the person, so connecting to another machine does not
/// repaint the app with that machine's choices.
///
/// This reads the settings *source*, not the effective settings: core fills
/// unset fields with defaults no surface draws (see `docs/rune/CLEANUP.md`),
/// and an unset accent must mean Champagne.
fn read_view(transport: &dyn Transport) -> Option<ViewSettings> {
    let toml = ask_look_owner(transport, |owner| {
        let response = owner.send(ArchcarRequest::GetSettingsSource {
            repository: None,
            layer: None,
        })?;
        expect_response!(response, ArchcarResponse::SettingsSource { toml, .. } => toml)
    })
    .ok()?;
    let settings = repository_settings_from_toml(&toml).ok()?;
    Some(settings.customization.view)
}

/// Ask the daemon that owns the look. Settings reads and saves the look
/// through this, so it writes where [`read`] reads.
///
/// # Errors
/// When the owner cannot be reached, or whatever `ask` returns.
pub fn ask_look_owner<T>(
    transport: &dyn Transport,
    ask: impl FnOnce(&dyn Transport) -> Result<T, DaemonError>,
) -> Result<T, DaemonError> {
    if look_is_on(transport) {
        ask(transport)
    } else {
        ask(transport.pinned(&LOOK_OWNER)?.as_ref())
    }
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
