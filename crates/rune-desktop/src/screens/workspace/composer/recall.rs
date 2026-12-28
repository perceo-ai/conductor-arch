//! Up in an empty input brings back what was sent before.
//!
//! Up goes further back and Down comes forward again, to the empty input it
//! started from. It is only stepping while the input holds what a step put
//! there, untouched and with the caret at its end: change it, or move the
//! caret, and the arrows are the editor's again.

use rune::{Key, KeyEvent, Mods};

use super::document::{Document, Node};
use super::draft::Draft;
use super::model;
use crate::domain::chat::{Row, RowKind};
use crate::state::AppState;

/// How many messages sent from here are kept with their chips.
const KEPT: usize = 50;

/// Where a person is among their sent messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recall {
    /// Counted from the newest, which is 0.
    back: usize,
    /// What the step put in the input.
    shown: Document,
}

/// Keep `document`, which was sent, so that it comes back with its chips. A
/// message read back from the daemon has only their names.
pub fn remember(app: &mut AppState, thread_id: i64, document: Document) {
    let sent = &mut app.screens.workspace.composer.chat_mut(thread_id).sent;
    sent.push(document);
    if sent.len() > KEPT {
        sent.remove(0);
    }
}

/// Step through sent messages if `event` asks for it. Returns whether it
/// used the key.
pub fn key(app: &mut AppState, thread_id: i64, event: &KeyEvent) -> bool {
    let older = match event.key {
        Key::Up => true,
        Key::Down => false,
        _ => return false,
    };
    if event.mods != Mods::NONE {
        return false;
    }
    let key = model::draft_key(app, thread_id);
    let composer = &app.screens.workspace.composer;
    // A queued message is being changed: an old one has no place in it.
    if composer.editing(thread_id).is_some() {
        return false;
    }
    let draft = composer.draft(&key);
    let recall = composer.chat(thread_id).and_then(|chat| chat.recall.as_ref());
    let at = recall.filter(|recall| is_untouched(draft, recall)).map(|recall| recall.back);
    if at.is_none() && !draft.edit.text.is_empty() {
        return false;
    }
    let back = match (at, older) {
        (None, false) => return false,
        (None, true) => Some(0),
        (Some(back), true) => Some(back + 1),
        (Some(back), false) => back.checked_sub(1),
    };
    let shown = back.map(|back| (back, history(app, thread_id).into_iter().nth_back(back)));
    let (recall, document) = match shown {
        // Past the newest: the empty input again.
        None => (None, Document::default()),
        Some((back, Some(shown))) => (Some(Recall { back, shown: shown.clone() }), shown),
        // The oldest stays. With nothing sent yet, the key was not for this.
        Some((_, None)) => return at.is_some(),
    };
    let composer = &mut app.screens.workspace.composer;
    let draft = composer.draft_mut(key);
    let mut fresh = Draft::default();
    fresh.append(&document);
    fresh.edit.focused = draft.edit.focused;
    *draft = fresh;
    composer.touched();
    let chat = composer.chat_mut(thread_id);
    chat.recall = recall;
    // A message that ends in a mention does not open the mention menu, which
    // would take the next arrow.
    chat.menu_dismissed = true;
    true
}

fn is_untouched(draft: &Draft, recall: &Recall) -> bool {
    let end = draft.edit.text.len();
    draft.edit.range() == (end, end) && draft.document() == recall.shown
}

/// What the person sent in this chat, oldest first: the messages in the
/// timeline, those still waiting, and what was sent from here and shows in
/// neither, such as a change asked for in a plan. The same message twice in
/// a row is one step.
fn history(app: &AppState, thread_id: i64) -> Vec<Document> {
    let sent = app.screens.workspace.composer.chat(thread_id).map_or(&[][..], |chat| &chat.sent);
    let mut history: Vec<Document> = Vec::new();
    let mut add = |document: Document| {
        if !document.is_blank() && history.last() != Some(&document) {
            history.push(document);
        }
    };
    let mut seen = vec![false; sent.len()];
    let mut written = |text: &str| {
        let text = text.trim();
        let mut known = sent.iter().enumerate().rev();
        match known.find(|(_, document)| document.for_reader().trim() == text) {
            Some((index, document)) => {
                if let Some(seen) = seen.get_mut(index) {
                    *seen = true;
                }
                document.clone()
            }
            None => Document(vec![Node::Text(text.to_owned())]),
        }
    };
    if let Some(chat) = app.screens.workspace.chat.chat(thread_id) {
        let own = |row: &&Row| row.kind == RowKind::User && !row.automatic;
        for row in chat.rows.iter().filter(own) {
            add(written(&row.body));
        }
        for queued in &chat.queue {
            add(written(queued.visible_input.as_deref().unwrap_or(&queued.input)));
        }
    }
    for (document, seen) in sent.iter().zip(seen) {
        if !seen {
            add(document.clone());
        }
    }
    history
}
