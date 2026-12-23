//! Where a message to the Archductor is written.
//!
//! STAND-IN for the WP-11 composer: one box and a Send button, enough to
//! talk to an Archductor. It has no model, effort or attachment controls,
//! no queue and no slash commands; those arrive with the real composer,
//! which replaces [`view`] and keeps `Msg::Send` as the way a message goes.
//! An Archductor's agent is fixed when it is made, so the real composer must
//! not offer another agent's models here.

use archductor_core::archductors::Archductor;
use rune::{El, Key, KeyEvent, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, TextArea};

use super::update::{Msg, update};
use crate::screens::dialogs::form::EditLens;
use crate::state::AppState;
use crate::strings::archductor as copy;
use crate::theme::{size, space};
use crate::ui::{Ui, icons};

/// The fewest and the most lines the box shows before it scrolls.
const ROWS: (usize, usize) = (1, 8);

/// Reaches the text being written to Archductor `id`.
fn draft_text(id: i64) -> impl EditLens {
    move |app| {
        app.screens
            .archductor
            .drafts
            .get_mut(&id)
            .map(|draft| &mut draft.text)
    }
}

pub fn view(app: &AppState, ui: &Ui, archductor: &Archductor) -> Option<El> {
    let id = archductor.id;
    let draft = app.screens.archductor.drafts.get(&id)?;
    let blank = draft.text.text.trim().is_empty();
    let area = TextArea::new(&draft.text)
        .label(copy::MESSAGE)
        .placeholder(copy::message_placeholder(&archductor.name))
        .width(None)
        .auto_grow(ROWS.0, ROWS.1)
        .on_edit_opt(draft_text(id))
        // Return sends; Shift+Return adds a line.
        .on_key_preview(move |app: &mut AppState, event: &KeyEvent, _: &mut Tx| {
            let sends = event.key == Key::Enter && !event.mods.shift;
            if sends {
                update(app, Msg::Send(id));
            }
            sends
        })
        .build(&ui.kit)
        .key("archductor-message");
    let send = Button::new(copy::SEND)
        .variant(if draft.sending {
            ButtonVariant::Loading
        } else {
            ButtonVariant::Contrast
        })
        .leading_with(|color| icon(&icons::SEND, size::ICON).color(color))
        .disabled(blank || draft.sending)
        .on_press(move |app: &mut AppState| update(app, Msg::Send(id)))
        .build(&ui.kit)
        .key("archductor-send");
    Some(
        col().w_full().items_center().px(space::PAGE).pb(space::PAGE).child(
            row()
                .w_full()
                .max_w(size::CHAT_COLUMN)
                .items_end()
                .gap(space::MD)
                .child(col().grow(1.0).shrink().min_w(0.0).child(area))
                .child(send),
        ),
    )
}
