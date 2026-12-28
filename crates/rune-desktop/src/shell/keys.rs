//! Keys the keymap does not cover: modifier presses on their own, and
//! typing while nothing that takes text has the keyboard. Every shortcut is
//! a command, declared in `commands` and matched by Rune.

use rune::{Key, KeyEvent, Modifier, Tx};

use crate::screens::workspace::composer;
use crate::state::AppState;

/// Show shortcut hints while Alt is held. That never uses the key, so Alt
/// keeps working as a modifier for everything else. Text goes to the message
/// of the chat on show.
pub fn on_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if let Key::Modifier { modifier, pressed } = event.key
        && matches!(modifier, Modifier::AltLeft | Modifier::AltRight)
    {
        state.shell.hints = pressed;
    } else if state.shell.hints {
        // Alt went on to be part of a shortcut: the hints have done their job.
        state.shell.hints = false;
    }
    composer::typed_elsewhere(state, event, tx)
}
