//! Quoting: text selected in a chat goes into its next message as a chip.

use rune::{PopupItem, PopupMenu, Tx};

use super::document::Chip;
use super::limits::PASTE_AS_FILE_OVER;
use super::{keys, model, paste};
use crate::screens::workspace::chat;
use crate::state::AppState;
use crate::strings::composer as copy;

const QUOTE_ITEM: &str = "quote";

/// The text menu of a chat, with the way to quote what is selected.
#[must_use]
pub fn offer(selected: &str, menu: PopupMenu) -> PopupMenu {
    if selected.trim().is_empty() {
        menu
    } else {
        menu.item(PopupItem::new(QUOTE_ITEM, copy::QUOTE))
    }
}

/// `item` of that menu was picked in chat `thread_id`.
pub fn picked(app: &mut AppState, thread_id: i64, item: &str, selected: &str, tx: &mut Tx) {
    if item == QUOTE_ITEM {
        add(app, thread_id, selected, tx);
    }
}

/// The text selected in the rows of chat `thread_id`. A selection anywhere
/// else on screen is not the chat's to quote.
#[must_use]
pub fn selected(thread_id: i64, tx: &Tx) -> Option<String> {
    let selection = tx.text_selection()?;
    let rows = chat::keys::rows(thread_id);
    let in_rows = |path: &str| path.split('/').any(|part| part == rows);
    let first = selection.texts().first()?;
    in_rows(first.path()).then(|| selection.text().to_owned())
}

/// Put `text` into the message of chat `thread_id` as a quote, and the
/// caret after it. One too long to read in a message becomes a file, as a
/// paste of that length does.
pub fn add(app: &mut AppState, thread_id: i64, text: &str, tx: &mut Tx) {
    let text = text.trim_matches('\n').trim_end();
    if text.trim().is_empty() {
        return;
    }
    if text.chars().count() > PASTE_AS_FILE_OVER {
        paste::save_text(app, thread_id, text.to_owned());
    } else {
        let key = model::draft_key(app, thread_id);
        let composer = &mut app.screens.workspace.composer;
        let quote = Chip::Quote { text: text.to_owned() };
        composer.draft_mut(key).insert_chip(None, quote);
        composer.touched();
    }
    tx.clear_text_selection();
    tx.focus(keys::input(thread_id), true);
}
