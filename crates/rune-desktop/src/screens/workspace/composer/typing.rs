//! Typing with the keyboard nowhere in particular writes a message.
//!
//! A key press reaches this only when the focused control had no use for
//! it, or when nothing has focus.

use rune::{Key, KeyEvent, Mods, Tx};

use super::update::{Msg, focused_chat, update};
use super::{keys, model};
use crate::domain::chat::ask;
use crate::screens::workspace::chats;
use crate::state::AppState;

/// Put what was typed in the message of the chat on show, and give that
/// message the keyboard. Returns whether it used the key.
pub fn typed_elsewhere(app: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Key::Text(text) = &event.key else {
        return false;
    };
    let mods = Mods {
        shift: false,
        ..event.mods
    };
    // Space is left alone: it presses buttons and pages through text.
    if mods != Mods::NONE || text.trim().is_empty() || tx.text_focused() || is_covered(app) {
        return false;
    }
    let Some(thread_id) = focused_chat(app).filter(|chat| can_be_seen(app, *chat)) else {
        return false;
    };
    // Numbers answer an ask. One that came too soon, or names no answer,
    // is not the start of a message.
    let chat = app.screens.workspace.chat.chat(thread_id);
    let asked = chat.is_some_and(|chat| ask::banner(&chat.interactions).is_some());
    if asked && text.chars().all(|typed| typed.is_ascii_digit()) {
        return false;
    }
    let key = model::draft_key(app, thread_id);
    let draft = app.screens.workspace.composer.draft_mut(key);
    // At the caret, and never over a selection nobody can see.
    let (_, end) = draft.edit.range();
    draft.edit.set_caret(end);
    draft.edit.insert(text);
    tx.focus(keys::input(thread_id), true);
    update(app, Msg::Edited { thread_id });
    true
}

/// A menu, a dialog or the palette is over the page.
fn is_covered(app: &AppState) -> bool {
    app.shell.palette.open || !app.overlays.stack.layers().is_empty()
}

/// Whether the message of chat `thread_id` is on screen: an open file
/// stands in front of the chat and its message.
fn can_be_seen(app: &AppState, thread_id: i64) -> bool {
    chats::in_front(app).contains(&thread_id)
        || crate::screens::archductor::chat_on_screen(app) == Some(thread_id)
}
