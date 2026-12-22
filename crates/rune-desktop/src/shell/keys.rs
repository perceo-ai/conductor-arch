//! App-wide keyboard shortcuts. Screens handle their own keys on their own
//! elements; only what works everywhere belongs here.

use rune::{KeyEvent, Tx};

use crate::state::AppState;
use crate::update::{Msg, update};

/// Returns whether the key was used.
pub fn on_key(state: &mut AppState, event: &KeyEvent, _: &mut Tx) -> bool {
    let msg = if rune_kit::shell::is_sidebar_toggle(event) {
        Msg::ToggleSidebar
    } else if event.is_command('[') {
        Msg::Back
    } else if event.is_command(']') {
        Msg::Forward
    } else {
        return false;
    };
    update(state, msg);
    true
}
