//! Keeping presets in step with the daemon.
//!
//! Reads replace what is known; saves go out one at a time with the newest
//! version of each preset waiting behind. Every answer comes back through
//! `Daemon::run`, which drops it if the app has switched machine meanwhile,
//! so a save can never land on a machine the person has left.

use archductor_core::layout_presets::LayoutPreset as Record;

use super::model::{Preset, presets, wire};
use super::state::{self, Catalog};
use super::update::{Msg, update};
use crate::daemon::{DaemonError, layouts};
use crate::domain::LayoutPresetId;
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// The workspace came on show.
pub fn enter(app: &mut AppState) {
    if app.screens.workspace.workbench.catalog == Catalog::Unread {
        reload(app);
    }
    read_repository_default(app);
}

/// Read the saved presets.
pub fn reload(app: &mut AppState) {
    let workbench = &mut app.screens.workspace.workbench;
    if workbench.catalog == Catalog::Reading {
        return;
    }
    workbench.catalog = Catalog::Reading;
    app.daemon.clone().run(layouts::list, loaded);
}

fn loaded(app: &mut AppState, result: Result<Vec<Record>, DaemonError>) {
    let records = match result {
        Ok(records) => records,
        // An answer from the machine the app has left.
        Err(DaemonError::Superseded) => return,
        Err(error) => {
            // The built-ins still work; the next visit tries again.
            app.screens.workspace.workbench.catalog = Catalog::Unread;
            overlay::toast(app, Toast::warning(copy::NOT_LOADED).detail(&error.to_string()));
            return;
        }
    };
    let workbench = &mut app.screens.workspace.workbench;
    let mut unreadable = Vec::new();
    // The daemon lists its own built-ins too, in a format from before the
    // split tree. The app's own stand in for them.
    let mut saved: Vec<Preset> = records
        .iter()
        .filter(|record| !presets::is_builtin(&record.id))
        .map(|record| {
            let (preset, replaced) = wire::from_record(record);
            if replaced {
                unreadable.push(preset.name.clone());
            }
            preset
        })
        .collect();
    // What this window has changed and not yet saved wins over what was
    // read.
    for preset in &mut saved {
        if workbench.saving.pending(&preset.id)
            && let Some(local) = workbench.preset(&preset.id)
        {
            *preset = local.clone();
        }
    }
    let unsaved: Vec<Preset> = workbench
        .presets
        .iter()
        .filter(|local| {
            !local.builtin
                && workbench.saving.pending(&local.id)
                && !saved.iter().any(|preset| preset.id == local.id)
        })
        .cloned()
        .collect();
    workbench.presets.retain(|preset| preset.builtin);
    workbench.presets.extend(saved);
    workbench.presets.extend(unsaved);
    presets::order(&mut workbench.presets);
    workbench.catalog = Catalog::Ready;
    for name in unreadable {
        overlay::toast(app, Toast::warning(&copy::invalid(&name)));
    }
}

/// Read the default preset of the repository on show, once.
fn read_repository_default(app: &mut AppState) {
    let Some(repository) = state::workspace(app).map(|facts| facts.repository.clone()) else {
        return;
    };
    if app.screens.workspace.workbench.defaults.contains_key(&repository) {
        return;
    }
    let asked = repository.clone();
    app.daemon.clone().run(
        move |transport| layouts::repository_default(transport, &asked),
        move |app, result| {
            // A repository whose settings cannot be read has no default.
            if let Ok(default) = result {
                app.screens
                    .workspace
                    .workbench
                    .defaults
                    .insert(repository, default.map(LayoutPresetId));
            }
        },
    );
}

/// Save `preset`, after any save already under way.
pub fn save(app: &mut AppState, preset: Preset) {
    let saving = &mut app.screens.workspace.workbench.saving;
    if saving.in_flight.is_some() {
        saving.queued.retain(|queued| queued.id != preset.id);
        saving.queued.push(preset);
        return;
    }
    saving.in_flight = Some(preset.id.clone());
    let record = wire::to_record(&preset);
    app.daemon.clone().run(
        move |transport| layouts::save(transport, record),
        move |app, result| saved(app, &preset.id, result.map(|_| ())),
    );
}

fn saved(app: &mut AppState, id: &LayoutPresetId, result: Result<(), DaemonError>) {
    if matches!(result, Err(DaemonError::Superseded)) {
        return;
    }
    let saving = &mut app.screens.workspace.workbench.saving;
    saving.in_flight = None;
    let next = (!saving.queued.is_empty()).then(|| saving.queued.remove(0));
    if let Err(error) = result {
        let id = id.clone();
        let toast = Toast::error(copy::NOT_SAVED)
            .detail(&error.to_string())
            .action(copy::TRY_AGAIN, move |app| {
                // Whatever the preset looks like by now, not as it failed.
                if let Some(preset) = app.screens.workspace.workbench.preset(&id).cloned() {
                    save(app, preset);
                }
            });
        overlay::toast(app, toast);
    }
    if let Some(next) = next {
        save(app, next);
    }
}

/// Delete a saved preset on the daemon. It is already gone from this window.
pub fn delete(app: &mut AppState, preset: Preset) {
    let id = preset.id.0.clone();
    app.daemon.clone().run(
        move |transport| layouts::delete(transport, &id),
        move |app, result| match result {
            Ok(()) | Err(DaemonError::Superseded) => {}
            Err(error) => {
                // Still on the daemon, so put it back here.
                let workbench = &mut app.screens.workspace.workbench;
                workbench.presets.push(preset);
                presets::order(&mut workbench.presets);
                overlay::toast(app, Toast::error(copy::NOT_DELETED).detail(&error.to_string()));
            }
        },
    );
}

/// Make the preset on show the default for the repository on show.
pub fn set_repository_default(app: &mut AppState) {
    let Some(repository) = state::workspace(app).map(|facts| facts.repository.clone()) else {
        return;
    };
    let preset = state::active(app).clone();
    let (asked, id) = (repository.clone(), preset.id.0.clone());
    app.daemon.clone().run(
        move |transport| layouts::set_repository_default(transport, &asked, &id),
        move |app, result| match result {
            Ok(()) => {
                let workbench = &mut app.screens.workspace.workbench;
                workbench.defaults.insert(repository.clone(), Some(preset.id));
                workbench.status = Some(copy::default_set(&preset.name, &repository));
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let toast = Toast::error(&copy::default_not_set(&repository)).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        },
    );
}

/// The daemon's events were missed for a while: another app may have saved,
/// renamed or deleted a preset meanwhile.
pub fn resync(app: &mut AppState) {
    let workbench = &mut app.screens.workspace.workbench;
    workbench.defaults.clear();
    if workbench.catalog == Catalog::Ready {
        update(app, Msg::Reload);
    }
}
