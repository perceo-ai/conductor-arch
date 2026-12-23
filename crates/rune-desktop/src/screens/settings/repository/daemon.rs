//! What the section asks the daemon: read the layers, save one, switch a
//! prompt pack. Each is one job off the UI thread.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::draft::{self, Edits, Origin, Sources};
use super::{Layer, Packs, Target};
use crate::daemon::{DaemonError, Transport};
use crate::expect_response;
use crate::screens::settings::Loaded;
use crate::settings::{SettingKey, SettingsSource, Stored};
use crate::state::AppState;
use crate::strings::settings::repository as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// One layer's text.
fn source(
    transport: &dyn Transport,
    repository: Option<&str>,
    layer: Option<Layer>,
) -> Result<String, DaemonError> {
    let response = transport.send(ArchcarRequest::GetSettingsSource {
        repository: repository.map(str::to_owned),
        layer: layer.map(|layer| layer.wire().to_owned()),
    })?;
    expect_response!(response, ArchcarResponse::SettingsSource { toml, .. } => toml)
}

/// What `load` brings back, still as text: parsing happens on the UI thread.
struct Fetched {
    here: String,
    below: Vec<(Origin, String)>,
    effective: Option<String>,
    packs: Packs,
}

fn fetch(transport: &dyn Transport, target: &Target) -> Result<Fetched, DaemonError> {
    let repository = target.repository();
    let (here, below) = match (repository, target.layer) {
        (None, _) => (source(transport, None, None)?, Vec::new()),
        (Some(_), Layer::Shared) => (
            source(transport, repository, Some(Layer::Shared))?,
            vec![(Origin::Global, source(transport, None, None)?)],
        ),
        (Some(_), Layer::Local) => (
            source(transport, repository, Some(Layer::Local))?,
            vec![
                (Origin::Shared, source(transport, repository, Some(Layer::Shared))?),
                (Origin::Global, source(transport, None, None)?),
            ],
        ),
    };
    // The merged view and the packs are extras: the page works without
    // them, so a daemon that cannot answer does not fail the load.
    let effective = transport
        .send(ArchcarRequest::GetSettings {
            repository: repository.map(str::to_owned),
        })
        .and_then(|response| expect_response!(response, ArchcarResponse::Settings { toml, .. } => toml))
        .ok();
    let packs = repository
        .and_then(|repository| {
            transport
                .send(ArchcarRequest::ListPromptPacks {
                    repository: repository.to_owned(),
                })
                .ok()
        })
        .and_then(packs_in)
        .unwrap_or_default();
    Ok(Fetched {
        here,
        below,
        effective,
        packs,
    })
}

fn packs_in(response: ArchcarResponse) -> Option<Packs> {
    match response {
        ArchcarResponse::PromptPacks { packs, active, .. } => Some(Packs {
            names: packs,
            active,
        }),
        _ => None,
    }
}

fn parsed(fetched: Fetched) -> Result<(Sources, Packs), String> {
    let unreadable = |error: crate::settings::SourceError| {
        crate::strings::settings::because(copy::FILE_UNREADABLE, &error.to_string())
    };
    let here = SettingsSource::parse(&fetched.here).map_err(unreadable)?;
    // A lower layer that cannot be read only costs the "comes from" notes.
    let below = fetched
        .below
        .into_iter()
        .filter_map(|(origin, text)| Some((origin, SettingsSource::parse(&text).ok()?)))
        .collect();
    let effective = fetched
        .effective
        .and_then(|text| SettingsSource::parse(&text).ok());
    Ok((
        Sources {
            here,
            below,
            effective,
        },
        fetched.packs,
    ))
}

/// Read the layers for the scope on the page. What was typed is replaced.
pub fn load(app: &mut AppState) {
    let state = &mut app.screens.settings.repository;
    let target = state.target.clone();
    if !matches!(state.sources, Loaded::Ready(_)) {
        state.sources = Loaded::Loading;
    }
    let wanted = target.clone();
    app.daemon.clone().run(
        move |transport| fetch(transport, &wanted),
        move |app, result| {
            let state = &mut app.screens.settings.repository;
            // The person moved on while this was on its way.
            if state.target != target || matches!(result, Err(DaemonError::Superseded)) {
                return;
            }
            match result.map_err(|error| error.to_string()).and_then(parsed) {
                Ok((sources, packs)) => {
                    state.edits = Edits::showing(&sources.here);
                    state.sources = Loaded::Ready(sources);
                    state.packs = packs;
                }
                Err(reason) => {
                    state.edits = Edits::default();
                    state.sources = Loaded::Failed(reason);
                    state.packs = Packs::default();
                }
            }
        },
    );
}

/// Write `changes` to the layer on the page: read it again, change only
/// those keys, and send it back.
pub fn save(app: &mut AppState, changes: Vec<(SettingKey, Stored)>) {
    let state = &mut app.screens.settings.repository;
    state.saving = true;
    let target = state.target.clone();
    app.daemon.clone().run(
        move |transport| {
            let repository = target.repository();
            let layer = repository.map(|_| target.layer);
            let mut fresh = SettingsSource::parse(&source(transport, repository, layer)?)
                .map_err(|_| DaemonError::Invalid(copy::FILE_UNREADABLE))?;
            draft::apply(&mut fresh, &changes)
                .map_err(|_| DaemonError::Invalid(copy::FILE_UNREADABLE))?;
            let response = transport.send(ArchcarRequest::SaveSettings {
                repository: repository.map(str::to_owned),
                layer: layer.map(|layer| layer.wire().to_owned()),
                toml: fresh.text(),
            })?;
            expect_response!(response, ArchcarResponse::SettingsSaved { .. } => ())
        },
        |app, result| {
            app.screens.settings.repository.saving = false;
            match result {
                Ok(()) => {
                    overlay::toast(app, Toast::success(copy::SAVED));
                    load(app);
                    // Other screens read these settings through the inventory.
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

/// Make `pack` the repository's prompt pack. It applies at once.
pub fn switch_pack(app: &mut AppState, pack: String) {
    let Some(repository) = app
        .screens
        .settings
        .repository
        .target
        .repository()
        .map(str::to_owned)
    else {
        return;
    };
    let request = ArchcarRequest::SetActivePromptPack {
        repository,
        pack: pack.clone(),
    };
    app.daemon.clone().request(request, move |app, response| {
        match response.map(packs_in) {
            Ok(Some(packs)) => {
                app.screens.settings.repository.packs = packs;
                overlay::toast(app, Toast::success(&copy::pack_switched(&pack)));
            }
            Err(DaemonError::Superseded) => {}
            Ok(None) => overlay::toast(app, Toast::error(copy::PACK_FAILED)),
            Err(error) => {
                overlay::toast(app, Toast::error(copy::PACK_FAILED).detail(&error.to_string()));
                load(app);
            }
        }
    });
}
