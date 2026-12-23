//! Layout presets as the daemon keeps them: the saved ones, and each
//! repository's default.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::layout_presets::LayoutPreset;
use archductor_core::settings::repository_settings_from_toml;

use super::error::DaemonError;
use super::transport::Transport;
use crate::expect_response;

/// Every preset the daemon has, its own built-in records included.
/// Blocking: call it through `Daemon::run`.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn list(transport: &dyn Transport) -> Result<Vec<LayoutPreset>, DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::ListLayoutPresets)?,
        ArchcarResponse::LayoutPresets { presets } => presets
    )
}

/// The preset a repository's workspaces open in, when it names one.
///
/// # Errors
/// When the daemon cannot be reached, refuses, or sends settings that do not
/// parse.
pub fn repository_default(
    transport: &dyn Transport,
    repository: &str,
) -> Result<Option<String>, DaemonError> {
    let toml = expect_response!(
        transport.send(ArchcarRequest::GetSettings {
            repository: Some(repository.to_owned()),
        })?,
        ArchcarResponse::Settings { toml, .. } => toml
    )?;
    // Core's own parser, not a pattern over the text as Electron did.
    let settings =
        repository_settings_from_toml(&toml).map_err(|_| DaemonError::UnexpectedResponse)?;
    Ok(settings
        .customization
        .view
        .default_layout_preset
        .filter(|id| !id.trim().is_empty()))
}

/// Save a preset, new or changed. Returns the record as stored.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn save(transport: &dyn Transport, preset: LayoutPreset) -> Result<LayoutPreset, DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::SaveLayoutPreset { preset })?,
        ArchcarResponse::LayoutPresetSaved { preset } => preset
    )
}

/// Delete a saved preset, for every app connected to this daemon.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn delete(transport: &dyn Transport, id: &str) -> Result<(), DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::DeleteLayoutPreset { id: id.to_owned() })?,
        ArchcarResponse::Ack => ()
    )
}

/// Make a preset the one a repository's workspaces open in.
///
/// # Errors
/// When the daemon cannot be reached or refuses.
pub fn set_repository_default(
    transport: &dyn Transport,
    repository: &str,
    preset_id: &str,
) -> Result<(), DaemonError> {
    expect_response!(
        transport.send(ArchcarRequest::SetProjectDefaultPreset {
            repository: repository.to_owned(),
            preset_id: preset_id.to_owned(),
        })?,
        ArchcarResponse::Ack => ()
    )
}
