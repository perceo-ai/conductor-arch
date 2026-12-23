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
    let state = &mut app.screens.settings.appearance;
    if !matches!(state.loaded, Loaded::Ready(_)) {
        state.loaded = Loaded::Loading;
    }
    app.daemon.clone().run(
        |transport| inventory::ask_look_owner(transport, read),
        |app, result| {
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
                    state.draft = Draft::showing(&saved);
                    state.loaded = Loaded::Ready(Ready { source, saved });
                }
                Err(reason) => {
                    state.draft = Draft::default();
                    state.loaded = Loaded::Failed(reason);
                }
            }
        },
    );
}

/// The page holds `source`, the file as `written` was just saved into it.
/// A change on the page that was not among them is kept, still to be
/// saved: the palette saves only its own keys while the page may hold
/// other edits.
fn hold_saved(app: &mut AppState, source: SettingsSource, written: &[SettingKey]) {
    let state = &mut app.screens.settings.appearance;
    let saved = Saved::read(&source);
    state.draft = match &state.loaded {
        Loaded::Ready(before) => state.draft.rebased(&before.saved, &saved, written),
        Loaded::Loading | Loaded::Failed(_) => Draft::showing(&saved),
    };
    state.loaded = Loaded::Ready(Ready { source, saved });
    // A preview worked out on the file as it was is out of date, but is
    // kept: it is what tells `tick` to put the saved look back. No preview
    // is made for no writes, so none will match these.
    if let Some(preview) = &mut state.preview {
        preview.writes.clear();
    }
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
        move |app, result| {
            app.screens.settings.appearance.saving = false;
            match result {
                Ok(toml) => {
                    // The page and the look move together, in this one
                    // answer: a frame between them would preview the page's
                    // edits on the file as it was, and a read of the file
                    // after this could be overtaken. `toml` is the file as
                    // the daemon now holds it.
                    match SettingsSource::parse(&toml) {
                        Ok(source) => hold_saved(app, source, &written),
                        Err(_) => load(app),
                    }
                    if let Some(look) = draft::look(&toml) {
                        adopt(app, look);
                    }
                    overlay::toast(app, Toast::success(copy::SAVED));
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
