//! The keyboard shortcut list and the hints shown while Alt is held.

pub const TITLE: &str = "Keyboard shortcuts";
pub const CLOSE: &str = "Close";
pub const UNASSIGNED: &str = "No shortcut";
/// A command's alternative shortcuts, read aloud.
#[must_use]
pub fn alternatives(keys: &[String]) -> String {
    keys.join(" or ")
}

/// `key` is the Alt key as this platform draws it.
#[must_use]
pub fn hold_for_hints(key: &str) -> String {
    format!("Hold {key} to see shortcuts on the controls they belong to.")
}

/// A hint's accessible name: the command and its keys.
#[must_use]
pub fn hint(command: &str, keys: &str) -> String {
    format!("{command}: {keys}")
}
