//! The keyboard rows: one recorder per command. Press it, then press the
//! keys; Escape cancels and Backspace removes the shortcut.
//!
//! The commands and the rules for changing their keys come from
//! `commands.rs`, which is a stand-in until the commands package lands.

use std::collections::HashMap;

use rune::{El, LiveRegion, Shortcut, ShortcutError, Tx};
use rune_kit::{ShortcutRecorder, ShortcutRecorderState};

use super::commands::{self, COMMANDS, Command, RebindError};
use crate::screens::settings::row::SettingRow;
use crate::screens::settings::{Msg as Settings, send};
use crate::settings::Keymap;
use crate::state::AppState;
use crate::strings::settings::general as copy;
use crate::theme::size;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::ui::{self, StatusTone, Ui, icons};
use crate::update::save_prefs;

/// A recorder for every command, showing the keys `keymap` gives it.
pub fn recorders(keymap: &Keymap) -> HashMap<&'static str, ShortcutRecorderState> {
    COMMANDS
        .iter()
        .map(|command| {
            (
                command.id,
                ShortcutRecorderState::new(commands::shortcut(keymap, command)),
            )
        })
        .collect()
}

fn recorder<'a>(app: &'a mut AppState, command: &'static Command) -> &'a mut ShortcutRecorderState {
    let keymap = &app.prefs.keymap;
    app.screens
        .settings
        .general
        .recorders
        .entry(command.id)
        .or_insert_with(|| ShortcutRecorderState::new(commands::shortcut(keymap, command)))
}

/// Why the keys were refused, for the line under the recorder.
fn refusal(keymap: &Keymap, command: &Command, shortcut: Option<&Shortcut>) -> String {
    let Some(shortcut) = shortcut else {
        return String::new();
    };
    let keys = commands::keys_label(shortcut);
    let mut scratch = keymap.clone();
    match commands::rebind(&mut scratch, command, Some(shortcut)) {
        Err(RebindError::Taken(other)) => copy::taken(&keys, other.label),
        Err(RebindError::Unusable) | Ok(()) => copy::refused(&keys),
    }
}

fn rebind(
    app: &mut AppState,
    command: &'static Command,
    shortcut: Option<&Shortcut>,
    tx: &mut Tx,
) -> Result<(), ShortcutError> {
    commands::rebind(&mut app.prefs.keymap, command, shortcut).map_err(|error| match error {
        RebindError::Taken(_) => ShortcutError::Conflict,
        RebindError::Unusable => ShortcutError::Unsupported,
    })?;
    save_prefs(app);
    let keys = shortcut.map(commands::keys_label);
    tx.announce(
        copy::rebound(command.label, keys.as_deref()),
        LiveRegion::Polite,
    );
    Ok(())
}

/// Put `id` back on its original keys.
pub fn reset(app: &mut AppState, id: &str) {
    let Some(command) = COMMANDS.iter().find(|command| command.id == id) else {
        return;
    };
    match commands::reset(&mut app.prefs.keymap, command) {
        Ok(_) => {
            *recorder(app, command) =
                ShortcutRecorderState::new(commands::shortcut(&app.prefs.keymap, command));
            save_prefs(app);
        }
        Err(RebindError::Taken(other)) => {
            let keys = command
                .keys
                .parse::<Shortcut>()
                .map(|shortcut| commands::keys_label(&shortcut))
                .unwrap_or_default();
            overlay::toast(app, Toast::error(&copy::taken(&keys, other.label)));
        }
        Err(RebindError::Unusable) => {}
    }
}

/// One row per command.
pub fn rows(app: &AppState, ui: &Ui) -> Vec<El> {
    let state = &app.screens.settings;
    COMMANDS
        .iter()
        .filter_map(|command| {
            let recording = state.general.recorders.get(command.id)?;
            let keymap = app.prefs.keymap.clone();
            let control = ShortcutRecorder::new(
                format!("shortcut-{}", command.id),
                recording,
                move |app: &mut AppState| recorder(app, command),
            )
            .label(command.label)
            .width(size::SETTINGS_CONTROL)
            .on_change(move |app: &mut AppState, shortcut: Option<&Shortcut>, tx: &mut Tx| {
                rebind(app, command, shortcut, tx)
            })
            .error_message(move |_, shortcut| refusal(&keymap, command, shortcut))
            .build(&ui.kit);
            let row = SettingRow::new(command.id, command.label)
                .found(state.found == Some(command.id));
            let row = if commands::is_changed(&app.prefs.keymap, command) {
                row.note(StatusTone::Active, copy::CHANGED).trailing(
                    ui::icon_button(&icons::RESTORE, &copy::reset(command.label))
                        .on_press(send(Settings::General(super::Msg::ResetShortcut(command.id))))
                        .build(&ui.kit)
                        .key(format!("shortcut-{}-reset", command.id)),
                )
            } else {
                row
            };
            Some(row.build(ui, control))
        })
        .collect()
}
