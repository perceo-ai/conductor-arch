//! The keyboard rows: one recorder per command, under the same headings the
//! shortcut list uses. Press a recorder, then press the keys; Escape cancels
//! and Backspace removes the shortcut.
//!
//! The commands, their keys and the rules for changing them are
//! `crate::commands`. A row shows and changes a command's first shortcut;
//! a command that ships with two keeps both until it is changed.

use std::collections::HashMap;

use rune::{Chord, El, LiveRegion, Shortcut, ShortcutError, Tx};
use rune_kit::{ShortcutRecorder, ShortcutRecorderState};

use crate::commands::keymap::{self, RebindError};
use crate::commands::{COMMANDS, Command, CommandId, Group};
use crate::screens::settings::row::{SettingRow, group};
use crate::settings::Keymap;
use crate::state::AppState;
use crate::strings::settings::general as copy;
use crate::theme::size;
use crate::ui::{self, StatusTone, Ui, icons};

/// The keys a command was last refused, and why. Kept so the line under the
/// recorder can say which command has them.
pub type Refusal = Option<(CommandId, RebindError)>;

fn shown(keymap: &Keymap, command: CommandId) -> Option<Shortcut> {
    keymap::keys(keymap, command)
        .first()?
        .to_string()
        .parse()
        .ok()
}

/// A recorder for every command, showing the keys `keymap` gives it.
pub fn recorders(keymap: &Keymap) -> HashMap<CommandId, ShortcutRecorderState> {
    COMMANDS
        .iter()
        .map(|command| {
            (
                command.id,
                ShortcutRecorderState::new(shown(keymap, command.id)),
            )
        })
        .collect()
}

fn recorder(app: &mut AppState, command: CommandId) -> &mut ShortcutRecorderState {
    let keymap = &app.prefs.keymap;
    app.screens
        .settings
        .general
        .recorders
        .entry(command)
        .or_insert_with(|| ShortcutRecorderState::new(shown(keymap, command)))
}

/// The chord a recorded shortcut stands for. The recorder reports the
/// platform's own modifier (Command on macOS, Control elsewhere); the keymap
/// stores that as `mod`, so a saved shortcut works on any computer.
fn chord_of(shortcut: &Shortcut) -> Option<Chord> {
    let primary = if cfg!(target_os = "macos") {
        "super"
    } else {
        "ctrl"
    };
    // `Shortcut` prints as `ctrl+shift+k`, which the chord parser reads.
    let spelled: Vec<String> = shortcut
        .to_string()
        .split('+')
        .map(|part| {
            if part == primary {
                "mod".to_owned()
            } else {
                part.to_owned()
            }
        })
        .collect();
    spelled.join("+").parse().ok()
}

fn rebind(
    app: &mut AppState,
    command: &'static Command,
    shortcut: Option<&Shortcut>,
    tx: &mut Tx,
) -> Result<(), ShortcutError> {
    let keys = match shortcut {
        Some(shortcut) => vec![chord_of(shortcut).ok_or(ShortcutError::Unsupported)?],
        None => Vec::new(),
    };
    let outcome = keymap::rebind(app, tx, command.id, keys);
    app.screens.settings.general.refusal = outcome.err().map(|error| (command.id, error));
    outcome.map_err(|error| match error {
        RebindError::Taken(_) => ShortcutError::Conflict,
        RebindError::NeedsModifier => ShortcutError::Unsupported,
    })?;
    let keys = keymap::label(&app.prefs.keymap, command.id);
    tx.announce(
        copy::rebound(command.label, keys.as_deref()),
        LiveRegion::Polite,
    );
    Ok(())
}

/// Put `command` back on the keys it ships with.
fn reset(app: &mut AppState, tx: &mut Tx, command: &'static Command) {
    keymap::reset(app, tx, command.id);
    let keys = shown(&app.prefs.keymap, command.id);
    *recorder(app, command.id) = ShortcutRecorderState::new(keys);
    app.screens.settings.general.refusal = None;
    let keys = keymap::label(&app.prefs.keymap, command.id);
    tx.announce(
        copy::rebound(command.label, keys.as_deref()),
        LiveRegion::Polite,
    );
}

/// Why the keys were refused, for the line under the recorder.
fn refusal(refusal: Refusal, command: CommandId, shortcut: Option<&Shortcut>) -> String {
    let keys = shortcut
        .and_then(chord_of)
        .map(|chord| chord.label())
        .unwrap_or_default();
    match refusal {
        Some((refused, RebindError::Taken(other))) if refused == command => {
            copy::taken(&keys, other.spec().label)
        }
        _ => copy::refused(&keys),
    }
}

fn row(app: &AppState, ui: &Ui, command: &'static Command) -> Option<El> {
    let state = &app.screens.settings;
    let id = command.id.id();
    let recording = state.general.recorders.get(&command.id)?;
    let refused = state.general.refusal;
    let control = ShortcutRecorder::new(
        format!("shortcut-{id}"),
        recording,
        move |app: &mut AppState| recorder(app, command.id),
    )
    .label(command.label)
    .width(size::SETTINGS_CONTROL)
    .on_change(
        move |app: &mut AppState, shortcut: Option<&Shortcut>, tx: &mut Tx| {
            rebind(app, command, shortcut, tx)
        },
    )
    .error_message(move |_, shortcut| refusal(refused, command.id, shortcut))
    .build(&ui.kit);
    let built = SettingRow::new(id, command.label).found(state.found == Some(id));
    let changed = command
        .id
        .saved()
        .is_some_and(|saved| app.prefs.keymap.chords(&saved).is_some());
    let built = if changed {
        built.note(StatusTone::Active, copy::CHANGED).trailing(
            ui::icon_button(&icons::RESTORE, &copy::reset(command.label))
                .on_press(move |app: &mut AppState, tx: &mut Tx| reset(app, tx, command))
                .build(&ui.kit)
                .key(format!("shortcut-{id}-reset")),
        )
    } else {
        built
    };
    Some(built.build(ui, control))
}

/// The commands under their headings.
pub fn groups(app: &AppState, ui: &Ui) -> Vec<El> {
    Group::ALL
        .into_iter()
        .map(|heading| {
            let rows = COMMANDS
                .iter()
                .filter(|command| command.group == heading)
                .filter_map(|command| row(app, ui, command))
                .collect();
            group(ui, &copy::shortcuts_for(heading.title()), rows)
        })
        .collect()
}
