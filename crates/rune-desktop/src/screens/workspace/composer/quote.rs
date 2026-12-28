//! Quoting: text selected in a chat goes into its next message as a chip.

use rune::{PopupItem, PopupMenu, SelectionMenuContext, TextSelection, Tx};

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
pub fn picked(
    app: &mut AppState,
    thread_id: i64,
    item: &str,
    context: &SelectionMenuContext,
    tx: &mut Tx,
) {
    if item != QUOTE_ITEM {
        return;
    }
    // A selection over very many rows is given from their source already.
    let drawn = context.selection().filter(|selection| selection.text() == context.text());
    let text = drawn.map_or_else(
        || context.text().to_owned(),
        |selection| as_written(app, thread_id, selection),
    );
    add(app, thread_id, &text, tx);
}

/// `selection` as the markdown it was drawn from.
fn as_written(app: &AppState, thread_id: i64, selection: &TextSelection) -> String {
    let chat = app.screens.workspace.chat.chat(thread_id);
    chat.map_or_else(|| selection.text().to_owned(), |chat| chat::quoted(chat, selection))
}

/// What is selected in the rows of chat `thread_id`, as markdown. A
/// selection anywhere else on screen is not the chat's to quote.
#[must_use]
pub fn selected(app: &AppState, thread_id: i64, tx: &Tx) -> Option<String> {
    let selection = tx.text_selection()?;
    let rows = chat::keys::rows(thread_id);
    let in_rows = |path: &str| path.split('/').any(|part| part == rows);
    let first = selection.texts().first()?;
    in_rows(first.path()).then(|| as_written(app, thread_id, selection))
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
