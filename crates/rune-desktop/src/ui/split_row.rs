//! The surface of a row or card that opens something and has buttons of its
//! own beside that. Only part of it is the button that opens, but all of it
//! answers the pointer, so nothing lights up in halves.

use rune::{El, Tx};

use crate::state::AppState;
use crate::theme::Theme;

/// Have `opens`, the part that is the button, say when it is held down.
/// `key` names the row to [`surface`].
#[must_use]
pub fn opens(opens: El, key: &str) -> El {
    let key = key.to_owned();
    opens.on_pressing_change(move |app: &mut AppState, held: bool, _: &mut Tx| {
        let now = &mut app.overlays.held_row;
        if held {
            *now = Some(key.clone());
        } else if now.as_ref() == Some(&key) {
            *now = None;
        }
    })
}

/// Have the whole row answer the pointer, and more so while it is held.
#[must_use]
pub fn surface(app: &AppState, theme: &Theme, row: El, key: &str) -> El {
    let held = app.overlays.held_row.as_deref() == Some(key);
    let fill = if held {
        theme.overlay.selected
    } else {
        theme.overlay.hover
    };
    row.hover_fill(fill.into())
}
