//! Keys the keymap does not cover: modifier presses on their own. Every
//! shortcut is a command, declared in `commands` and matched by Rune.

use rune::{Key, KeyEvent, Modifier, Tx};

use crate::state::AppState;

/// Show shortcut hints while Alt is held. Never uses the key, so Alt keeps
/// working as a modifier for everything else.
pub fn on_key(state: &mut AppState, event: &KeyEvent, _: &mut Tx) -> bool {
    if let Key::Modifier { modifier, pressed } = event.key
        && matches!(modifier, Modifier::AltLeft | Modifier::AltRight)
    {
        state.shell.hints = pressed;
    } else if state.shell.hints {
        // Alt went on to be part of a shortcut: the hints have done their job.
        state.shell.hints = false;
    }
    false
}
