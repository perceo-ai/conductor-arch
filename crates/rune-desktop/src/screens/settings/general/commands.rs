//! SEAM: a stand-in for the commands package (WP-04, PR #340).
//!
//! The keyboard rows need three things from it: the list of commands, the
//! keys each one has, and a way to change them that refuses keys another
//! command holds. WP-04 owns all three (`commands::COMMANDS`,
//! `commands::keymap::{keys, rebind, reset}`). Until it lands this file
//! answers for a short list of commands, and a change here is saved in the
//! person's preferences but moves no real shortcut, because nothing reads
//! the keymap yet.
//!
//! When WP-04 merges: delete this file, point `shortcuts.rs` at
//! `commands::keymap`, and draw one row per entry of `commands::COMMANDS`.

use rune::{Chord, Shortcut};

use crate::settings::{CommandId, Keymap};
use crate::strings::settings::general as copy;

/// One command a person can give keys to.
#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    /// What its keys are saved under.
    pub id: &'static str,
    pub label: &'static str,
    /// Its original keys, as a chord.
    pub keys: &'static str,
}

pub const COMMANDS: &[Command] = &[
    command("open-palette", copy::OPEN_PALETTE, "mod+k"),
    command("show-shortcuts", copy::SHOW_SHORTCUTS, "mod+/"),
    command("go-to-settings", copy::GO_TO_SETTINGS, "mod+comma"),
    command("toggle-sidebar", copy::TOGGLE_SIDEBAR, "mod+b"),
    command("toggle-terminal", copy::TOGGLE_TERMINAL, "mod+j"),
    command("new-workspace", copy::NEW_WORKSPACE, "mod+n"),
    command("new-chat", copy::NEW_CHAT, "mod+t"),
    command("close-chat", copy::CLOSE_CHAT, "mod+w"),
    command("focus-composer", copy::FOCUS_COMPOSER, "mod+l"),
    command("save-file", copy::SAVE_FILE, "mod+s"),
];

const fn command(id: &'static str, label: &'static str, keys: &'static str) -> Command {
    Command { id, label, keys }
}

/// The keys were not given to the command.
#[derive(Debug, PartialEq, Eq)]
pub enum RebindError {
    /// Another command already has them.
    Taken(&'static Command),
    /// They cannot be written as a chord.
    Unusable,
}

/// The chord a recorded shortcut stands for. The recorder reports the
/// platform's own modifier (Command on macOS, Control elsewhere); the keymap
/// stores that as `mod`, so a saved shortcut works on any computer.
fn chord_of(shortcut: &Shortcut) -> Option<Chord> {
    let primary = if cfg!(target_os = "macos") { "super" } else { "ctrl" };
    let spelled: Vec<String> = shortcut
        .to_string()
        .split('+')
        .map(|part| if part == primary { "mod".to_owned() } else { part.to_owned() })
        .collect();
    spelled.join("+").parse().ok()
}

/// The chords `command` has: the person's own, or else its original keys.
fn chords(keymap: &Keymap, command: &Command) -> Vec<Chord> {
    let own = CommandId::new(command.id).and_then(|id| keymap.chords(&id).map(<[Chord]>::to_vec));
    own.unwrap_or_else(|| command.keys.parse().ok().into_iter().collect())
}

/// The first chord `command` has, if it has any.
#[must_use]
pub fn chord(keymap: &Keymap, command: &Command) -> Option<Chord> {
    chords(keymap, command).into_iter().next()
}

/// The same, in the form the recorder shows.
#[must_use]
pub fn shortcut(keymap: &Keymap, command: &Command) -> Option<Shortcut> {
    chord(keymap, command).and_then(|chord| chord.to_string().parse().ok())
}

/// Whether the person changed `command`'s keys.
#[must_use]
pub fn is_changed(keymap: &Keymap, command: &Command) -> bool {
    CommandId::new(command.id).is_some_and(|id| keymap.chords(&id).is_some())
}

/// The other command that has `wanted`, if one does.
fn holder(keymap: &Keymap, command: &Command, wanted: Chord) -> Option<&'static Command> {
    COMMANDS
        .iter()
        .find(|other| other.id != command.id && chords(keymap, other).contains(&wanted))
}

/// Give `command` the keys in `shortcut`, or none.
///
/// # Errors
/// [`RebindError::Taken`] when another command has those keys: it keeps
/// them, and nothing changes.
pub fn rebind(
    keymap: &mut Keymap,
    command: &Command,
    shortcut: Option<&Shortcut>,
) -> Result<(), RebindError> {
    let id = CommandId::new(command.id).ok_or(RebindError::Unusable)?;
    let Some(shortcut) = shortcut else {
        keymap.bind(id, []);
        return Ok(());
    };
    let chord = chord_of(shortcut).ok_or(RebindError::Unusable)?;
    if let Some(other) = holder(keymap, command, chord) {
        return Err(RebindError::Taken(other));
    }
    if command.keys.parse() == Ok(chord) {
        keymap.reset(&id);
    } else {
        keymap.bind(id, [chord]);
    }
    Ok(())
}

/// Go back to `command`'s original keys. Returns whether anything changed.
///
/// # Errors
/// [`RebindError::Taken`] when another command was given those keys in the
/// meantime.
pub fn reset(keymap: &mut Keymap, command: &Command) -> Result<bool, RebindError> {
    let id = CommandId::new(command.id).ok_or(RebindError::Unusable)?;
    if let Ok(original) = command.keys.parse()
        && let Some(other) = holder(keymap, command, original)
    {
        return Err(RebindError::Taken(other));
    }
    Ok(keymap.reset(&id))
}

/// How `shortcut` reads on this computer: "⌘K", "Ctrl+K".
#[must_use]
pub fn keys_label(shortcut: &Shortcut) -> String {
    chord_of(shortcut).map_or_else(|| shortcut.to_string(), |chord| chord.label())
}
