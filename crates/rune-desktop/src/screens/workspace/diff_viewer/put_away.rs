//! Lets go of a diff's drawn rows once the diff is off the screen.
//!
//! Rune keeps rows that are no longer shown, to bring them back quickly. The
//! Rune this app is pinned to can lose track of kept rows when it takes a
//! layout back, which it does when the control with the keyboard turns itself
//! off (a file's Save button, once pressed). Debug builds stop there. Rune
//! `2450d7f3` fixes it; this module can go once the pin is past that.

use rune::Tx;

use super::super::{chat_tabs, update::layout};
use crate::state::AppState;
use crate::ui::diff;

/// Once a frame: put away the rows of a diff that was shown and no longer is.
pub fn on_tick(app: &mut AppState, tx: &mut Tx) {
    let shown = shown(app);
    let state = &mut app.screens.workspace.diff_viewer;
    let gone = state.on_screen.iter().any(|diff| !shown.contains(diff));
    state.on_screen = shown;
    if gone {
        diff::forget_rows(tx);
    }
}

/// The diffs on screen: whose they are, and which of the diffs shown there.
fn shown(app: &AppState) -> Vec<(String, u64)> {
    if app.nav.workspace().is_none() {
        return Vec::new();
    }
    let state = &app.screens.workspace;
    layout(app)
        .workspaces
        .iter()
        .filter_map(|workspace| chat_tabs::diff_showing(app, *workspace))
        .map(|name| {
            let shown = state.diff_viewer.viewer(&name).shown;
            (name, shown)
        })
        .collect()
}
