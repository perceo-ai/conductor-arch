//! What the section asks the daemon: read the shared settings file, and
//! save the look into it. Both go to the daemon that owns the look, which is
//! this computer's even while another machine is selected.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::draft::{self, Draft, Saved};
use super::{Ready, adopt};
use crate::daemon::{DaemonError, Transport, inventory};
use crate::expect_response;
use crate::screens::settings::Loaded;
use crate::screens::settings::repository::apply;
use crate::settings::{SettingKey, SettingsSource, Stored};
use crate::state::AppState;
use crate::strings::appearance as copy;
use crate::strings::settings::because;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// The shared settings file's text.
fn read(owner: &dyn Transport) -> Result<String, DaemonError> {
    let response = owner.send(ArchcarRequest::GetSettingsSource {
        repository: None,
        layer: None,
    })?;
    expect_response!(response, ArchcarResponse::SettingsSource { toml, .. } => toml)
}

/// Read the look. What was changed on the page is replaced.
pub fn load(app: &mut AppState) {
    read_into(app, None);
}

/// Read the look again after `written` was saved. A change on the page that
/// was not among them is kept, still to be saved: the palette saves only its
/// own keys while the page may hold other edits.
fn reload_after_save(app: &mut AppState, written: Vec<SettingKey>) {
    read_into(app, Some(written));
}

/// Read the look into the page. With `keep`, the page's edits that are not
/// in it are moved onto what was read; without, the page shows the file.
fn read_into(app: &mut AppState, keep: Option<Vec<SettingKey>>) {
    let state = &mut app.screens.settings.appearance;
    if !matches!(state.loaded, Loaded::Ready(_)) {
        state.loaded = Loaded::Loading;
    }
    app.daemon.clone().run(
        |transport| inventory::ask_look_owner(transport, read),
        move |app, result| {
            if matches!(result, Err(DaemonError::Superseded)) {
                return;
            }
            let parsed = result.map_err(|error| error.to_string()).and_then(|text| {
                SettingsSource::parse(&text)
                    .map_err(|error| because(copy::FILE_UNREADABLE, &error.to_string()))
            });
            let state = &mut app.screens.settings.appearance;
            match parsed {
                Ok(source) => {
                    let saved = Saved::read(&source);
                    state.draft = match (&keep, &state.loaded) {
                        (Some(written), Loaded::Ready(before)) => {
                            state.draft.rebased(&before.saved, &saved, written)
                        }
                        _ => Draft::showing(&saved),
                    };
                    state.loaded = Loaded::Ready(Ready { source, saved });
                    // A preview worked out on the file as it was is stale.
                    state.preview = None;
                }
                Err(reason) => {
                    state.draft = Draft::default();
                    state.loaded = Loaded::Failed(reason);
                }
            }
        },
    );
}

/// Write `writes` to the shared settings file: read it again, change only
/// those keys, and send it back.
pub fn save(app: &mut AppState, writes: Vec<(SettingKey, Stored)>) {
    app.screens.settings.appearance.saving = true;
    let written: Vec<SettingKey> = writes.iter().map(|(key, _)| *key).collect();
    app.daemon.clone().run(
        move |transport| {
            inventory::ask_look_owner(transport, |owner| {
                let unreadable = |_| DaemonError::Invalid(copy::FILE_UNREADABLE);
                let mut fresh = SettingsSource::parse(&read(owner)?).map_err(unreadable)?;
                apply(&mut fresh, &writes).map_err(unreadable)?;
                let toml = fresh.text();
                let response = owner.send(ArchcarRequest::SaveSettings {
                    repository: None,
                    layer: None,
                    toml: toml.clone(),
                })?;
                expect_response!(response, ArchcarResponse::SettingsSaved { .. } => toml)
            })
        },
        |app, result| {
            app.screens.settings.appearance.saving = false;
            match result {
                Ok(toml) => {
                    if let Some(look) = draft::look(&toml) {
                        adopt(app, look);
                    }
                    overlay::toast(app, Toast::success(copy::SAVED));
                    reload_after_save(app, written);
                    // Other windows of the app read the look with the inventory.
                    crate::update::update(app, crate::update::Msg::Refresh);
                }
                Err(DaemonError::Superseded) => {}
                Err(error) => overlay::toast(
                    app,
                    Toast::error(copy::SAVE_FAILED).detail(&error.to_string()),
                ),
            }
        },
    );
}
