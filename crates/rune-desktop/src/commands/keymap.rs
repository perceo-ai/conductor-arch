//! The keymap: each command's default shortcuts, overlaid with the ones the
//! person chose, as a Rune [`Keymap`].
//!
//! Rune does the matching, the per-platform labels and the conflict search;
//! this module only decides which keys each command gets.

use rune::{KeyBinding, KeyBindings, KeySequence, Keymap, Tx};

use super::{COMMANDS, CommandId};
use crate::settings::KeymapOverrides;
use crate::state::AppState;
use crate::update::save_prefs;

/// Why a shortcut cannot be given to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebindError {
    /// The keys would type a character, so they would fire while writing.
    NeedsModifier,
    /// Another command already has these keys.
    Taken(CommandId),
}

/// The shortcuts a command ships with.
#[must_use]
pub fn defaults(command: CommandId) -> Vec<KeySequence> {
    // The table is checked by a test, so a row that does not parse cannot
    // ship; an unbound command is the safe reading of one that somehow did.
    KeyBindings::parse_alternatives(command.spec().keys)
        .map(KeyBindings::into_sequences)
        .unwrap_or_default()
}

/// The shortcuts a command has now: the person's, or else the defaults.
#[must_use]
pub fn keys(overrides: &KeymapOverrides, command: CommandId) -> Vec<KeySequence> {
    overrides
        .get(command)
        .map_or_else(|| defaults(command), <[KeySequence]>::to_vec)
}

/// The first shortcut of a command as key caps for this platform, such as
/// `["⌘", "K"]`. `None` when the command has no shortcut.
#[must_use]
pub fn keycaps(overrides: &KeymapOverrides, command: CommandId) -> Option<Vec<String>> {
    keys(overrides, command).first().map(KeySequence::keycaps)
}

/// The first shortcut of a command as one label, such as `⌘K`.
#[must_use]
pub fn label(overrides: &KeymapOverrides, command: CommandId) -> Option<String> {
    keys(overrides, command).first().map(KeySequence::label)
}

/// The Alt key as this platform draws it: `⌥` on macOS.
#[must_use]
pub fn alt_keycap() -> String {
    KeySequence::parse("alt+a")
        .ok()
        .and_then(|sequence| sequence.keycaps().into_iter().next())
        .unwrap_or_default()
}

/// The whole keymap, for Rune to match key presses against.
#[must_use]
pub fn build(overrides: &KeymapOverrides) -> Keymap {
    let mut keymap = Keymap::new();
    for command in COMMANDS {
        for sequence in keys(overrides, command.id) {
            keymap.push(KeyBinding::new(sequence, command.id.id()));
        }
    }
    keymap
}

/// Pairs of commands that share a shortcut, or where one command's shortcut
/// is the start of another's.
#[must_use]
pub fn conflicts(overrides: &KeymapOverrides) -> Vec<(CommandId, CommandId)> {
    let keymap = build(overrides);
    let command_at = |index: usize| {
        keymap
            .bindings()
            .get(index)
            .and_then(KeyBinding::action)
            .and_then(CommandId::parse)
    };
    keymap
        .detect_conflicts()
        .into_iter()
        .filter_map(|conflict| Some((command_at(conflict.first)?, command_at(conflict.second)?)))
        .collect()
}

/// Give `command` these shortcuts in place of the ones it has, and save.
/// An empty list leaves the command with none.
///
/// # Errors
/// [`RebindError`] when a shortcut would type text or belongs to another
/// command. Nothing changes in that case.
pub fn rebind(
    app: &mut AppState,
    tx: &mut Tx,
    command: CommandId,
    keys: Vec<KeySequence>,
) -> Result<(), RebindError> {
    if keys.iter().any(KeySequence::types_character) {
        return Err(RebindError::NeedsModifier);
    }
    let mut proposed = app.prefs.keymap.clone();
    proposed.set(command, keys);
    let taken = conflicts(&proposed)
        .into_iter()
        .find_map(
            |(first, second)| match (first == command, second == command) {
                (true, false) => Some(second),
                (false, true) => Some(first),
                _ => None,
            },
        );
    if let Some(other) = taken {
        return Err(RebindError::Taken(other));
    }
    apply(app, tx, proposed);
    Ok(())
}

/// Give `command` its default shortcuts back, and save. A default that the
/// person has since given to another command stays with that command.
pub fn reset(app: &mut AppState, tx: &mut Tx, command: CommandId) {
    let mut proposed = app.prefs.keymap.clone();
    proposed.reset(command);
    let clashes = |proposed: &KeymapOverrides| {
        conflicts(proposed)
            .iter()
            .any(|(first, second)| *first == command || *second == command)
    };
    if clashes(&proposed) {
        let free: Vec<KeySequence> = defaults(command)
            .into_iter()
            .filter(|sequence| {
                let mut alone = proposed.clone();
                alone.set(command, vec![sequence.clone()]);
                !clashes(&alone)
            })
            .collect();
        proposed.set(command, free);
    }
    apply(app, tx, proposed);
}

fn apply(app: &mut AppState, tx: &mut Tx, overrides: KeymapOverrides) {
    tx.set_keymap(build(&overrides));
    app.prefs.keymap = overrides;
    save_prefs(app);
}
