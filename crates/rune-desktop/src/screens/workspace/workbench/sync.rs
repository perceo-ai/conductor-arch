//! Keeping presets in step with the daemon.
//!
//! Reads replace what is known; saves go out one at a time with the newest
//! version of each preset waiting behind. Every answer comes back through
//! `Daemon::run`, which drops it if the app has switched machine meanwhile,
//! so a save can never land on a machine the person has left.

use archductor_core::layout_presets::LayoutPreset as Record;
use rune::Tx;

use super::model::{Preset, presets, wire};
use super::state::{self, Catalog};
use super::update::{Msg, update};
use crate::daemon::{DaemonError, layouts};
use crate::domain::LayoutPresetId;
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// The wait before the first quiet retry of a read the daemon was too slow
/// or too far away to answer, in seconds. Doubles with each miss.
const RETRY_FIRST: f32 = 5.0;
/// The longest wait between quiet retries, in seconds.
const RETRY_LONGEST: f32 = 60.0;

/// The workspace came on show, or the inventory was read while it was.
pub fn enter(app: &mut AppState) {
    let workbench = &app.screens.workspace.workbench;
    // A read that missed is already booked to run again; a visit in between
    // must not send it early, and again on every visit after.
    if workbench.catalog == Catalog::Unread && !workbench.retry.is_set() {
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
    workbench.retry.clear();
    app.daemon.clone().run(layouts::list, loaded);
}

/// Once a frame: a read that missed is sent again when its wait is over.
pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) {
    if app.screens.workspace.workbench.retry.poll(now, tx) {
        reload(app);
    }
}

/// The wait before retry number `misses` (counted from zero).
fn retry_delay(misses: u32) -> f32 {
    let factor = 1_u16.checked_shl(misses).unwrap_or(u16::MAX);
    (RETRY_FIRST * f32::from(factor)).min(RETRY_LONGEST)
}

pub(super) fn loaded(app: &mut AppState, result: Result<Vec<Record>, DaemonError>) {
    let records = match result {
        Ok(records) => records,
        // An answer from the machine the app has left.
        Err(DaemonError::Superseded) => return,
        Err(error) => {
            not_loaded(app, &error);
            return;
        }
    };
    let workbench = &mut app.screens.workspace.workbench;
    workbench.misses = 0;
    workbench.told = None;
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

/// The saved presets could not be read. The built-ins still work, so this
/// is worth a word only when waiting will not fix it.
fn not_loaded(app: &mut AppState, error: &DaemonError) {
    let workbench = &mut app.screens.workspace.workbench;
    workbench.catalog = Catalog::Unread;
    if error.is_outage() {
        // The daemon is slow or away, which the shell already says when it
        // lasts. Ask again after a wait, without a word.
        workbench.retry.set(retry_delay(workbench.misses));
        workbench.misses = workbench.misses.saturating_add(1);
        return;
    }
    // A refusal, or an answer this build cannot read: said once, not on
    // every visit. The next visit still tries again.
    if workbench.told.as_ref() == Some(error) {
        return;
    }
    workbench.told = Some(error.clone());
    overlay::toast(app, Toast::warning(copy::NOT_LOADED).detail(&error.to_string()));
}

/// Read the default preset of the repository on show, once.
fn read_repository_default(app: &mut AppState) {
    let Some(repository) = state::workspace(app).map(|facts| facts.repository.clone()) else {
        return;
    };
    let workbench = &mut app.screens.workspace.workbench;
    if workbench.defaults.contains_key(&repository) {
        return;
    }
    // Every inventory read comes through here; one question at a time.
    if !workbench.defaults_asked.insert(repository.clone()) {
        return;
    }
    let asked = repository.clone();
    let round = workbench.defaults_round;
    app.daemon.clone().run(
        move |transport| layouts::repository_default(transport, &asked),
        move |app, result| {
            if matches!(result, Err(DaemonError::Superseded)) {
                return;
            }
            let workbench = &mut app.screens.workspace.workbench;
            // Asked before a gap in the daemon's events: another app may
            // have changed the default since, and the read sent after the
            // gap is the one to believe.
            if workbench.defaults_round != round {
                return;
            }
            workbench.defaults_asked.remove(&repository);
            // A repository whose settings cannot be read has no default.
            if let Ok(default) = result {
                workbench.defaults.insert(repository, default.map(LayoutPresetId));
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

/// Make a preset the default for the repository on show.
pub fn set_repository_default(app: &mut AppState, id: &LayoutPresetId) {
    let Some(repository) = state::workspace(app).map(|facts| facts.repository.clone()) else {
        return;
    };
    let Some(preset) = app.screens.workspace.workbench.preset(id).cloned() else {
        return;
    };
    let (asked, id) = (repository.clone(), preset.id.0.clone());
    app.daemon.clone().run(
        move |transport| layouts::set_repository_default(transport, &asked, &id),
        move |app, result| match result {
            Ok(()) => {
                let shown = state::active(app).id.clone();
                let workbench = &mut app.screens.workspace.workbench;
                workbench.defaults.insert(repository.clone(), Some(preset.id));
                workbench.status = Some(copy::default_set(&preset.name, &repository));
                // A workspace with no choice of its own follows the default,
                // so the layout on show may just have changed. Revert then
                // goes back to that layout, not to the one left behind.
                let now = state::active(app);
                if now.id != shown {
                    let layout = now.layout.clone();
                    let workbench = &mut app.screens.workspace.workbench;
                    workbench.drag = None;
                    if let Some(edit) = &mut workbench.edit {
                        edit.snapshot = layout;
                    }
                }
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
    // A default still being read was asked for before the gap. Its answer
    // is not used, and the next visit asks again.
    workbench.defaults_asked.clear();
    workbench.defaults_round += 1;
    // A read that missed while the daemon was away need not sit out its wait
    // now that it is back.
    if workbench.catalog == Catalog::Ready || workbench.retry.is_set() {
        update(app, Msg::Reload);
    }
}
