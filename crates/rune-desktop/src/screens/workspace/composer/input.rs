//! The text input: typing, chips, the keys a mention menu takes, sending.

use rune::{El, Key, KeyEvent, Mods, PointerPress, Tx};

use super::document::Chip;
use super::limits::INPUT_ROWS;
use super::model::{self, Menu, Target};
use super::send::Delivery;
use super::update::{Msg, update};
use super::{keys, paste, recall, seams};
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::theme::{size, typography};
use crate::ui::Ui;

pub fn view(app: &AppState, ui: &Ui, target: &Target, open_menu: Option<&Menu>) -> El {
    let theme = &ui.theme;
    let thread_id = target.thread_id;
    let key = model::draft_key(app, thread_id);
    let draft = app.screens.workspace.composer.draft(&key);
    let field = rune::text_input(&draft.edit, typography::BODY.into())
        .key(keys::input(thread_id))
        .label(copy::INPUT_LABEL)
        .placeholder(placeholder(app, thread_id), theme.text.faint.into())
        .color(theme.text.body.into())
        .w_full()
        // One line of text is too short a target to press.
        .min_h(size::CONTROL)
        .wrap_anywhere()
        // Tab moves focus, or picks a mention: it never types a tab.
        .indent_with_tab(false)
        .pill_colors(theme.accent.wash.into(), Some(theme.accent.on_wash.into()))
        .on_edit(move |app: &mut AppState| {
            &mut app.screens.workspace.composer.draft_mut(key.clone()).edit
        })
        .on_input_change(move |app: &mut AppState, _: &mut Tx| {
            update(app, Msg::Edited { thread_id });
        })
        .on_input_selection(move |app: &mut AppState, _: &mut Tx| {
            update(app, Msg::Edited { thread_id });
        })
        .on_key_preview(move |app: &mut AppState, event: &KeyEvent, _: &mut Tx| {
            menu_key(app, thread_id, event) || recall::key(app, thread_id, event)
        })
        // Return while an input method is composing never gets here: Rune
        // keeps it for the input method.
        .on_submit(move |app: &mut AppState, _: &mut Tx| {
            let delivery = Delivery::Queue;
            update(app, Msg::Send { thread_id, delivery });
        })
        .on_input_paste(move |app: &mut AppState, content, _: &mut Tx| {
            paste::pasted(app, thread_id, content)
        })
        .on_pill_press(move |app: &mut AppState, id: &str, _: PointerPress, _: &mut Tx| {
            open_chip(app, thread_id, id)
        });
    // The input keeps focus while the menu is open, so it is the input that
    // tells assistive technology whose rows they are and which one is
    // highlighted, if any is.
    let field = match open_menu {
        Some(_) => field.role("combobox").expanded(true).controls(keys::menu(thread_id)),
        None => field,
    };
    let field = match open_menu.and_then(|menu| menu.cursor) {
        Some(row) => field.active_descendant(keys::menu_row(thread_id, row)),
        None => field,
    };
    rune::auto_grow(field, INPUT_ROWS.0, INPUT_ROWS.1)
}

pub(super) fn placeholder(app: &AppState, thread_id: i64) -> &'static str {
    let chat = app.screens.workspace.chat.chat(thread_id);
    if chat.is_some_and(super::super::chat::Chat::has_pending_plan) {
        copy::PLACEHOLDER_REVISING
    } else if chat.is_some_and(|chat| chat.plan.planning) {
        copy::PLACEHOLDER_PLANNING
    } else {
        copy::PLACEHOLDER
    }
}

/// The keys an open mention menu takes before the editor sees them. With no
/// menu open, only Escape, which ends the edit of a queued message. None while
/// an input method is composing.
fn menu_key(app: &mut AppState, thread_id: i64, event: &KeyEvent) -> bool {
    let key = model::draft_key(app, thread_id);
    if app.screens.workspace.composer.draft(&key).edit.is_composing() {
        return false;
    }
    let open = model::target(app, thread_id).and_then(|target| model::menu(app, &target));
    let plain = event.mods == Mods::NONE;
    let Some(menu) = open else {
        let leaves = plain
            && event.key == Key::Escape
            && app.screens.workspace.composer.editing(thread_id).is_some();
        if leaves {
            update(app, Msg::CancelEdit { thread_id });
        }
        return leaves;
    };
    let msg = match event.key {
        Key::Down => Msg::MenuStep { thread_id, step: 1 },
        Key::Up => Msg::MenuStep { thread_id, step: -1 },
        // With nothing highlighted, Return is for the message.
        Key::Enter if menu.cursor.is_none() => return false,
        Key::Enter | Key::Tab if plain => Msg::MenuPick { thread_id, row: None },
        Key::Escape => Msg::MenuDismiss { thread_id },
        _ => return false,
    };
    update(app, msg);
    true
}

/// A press on a file's chip opens the file. Any other chip takes the
/// caret as text would.
fn open_chip(app: &mut AppState, thread_id: i64, id: &str) -> bool {
    let key = model::draft_key(app, thread_id);
    let chip = app.screens.workspace.composer.draft(&key).chip(id).cloned();
    let (Some(Chip::File { path }), Some(target)) = (chip, model::target(app, thread_id)) else {
        return false;
    };
    seams::open_file(app, &target.workspace, &path);
    true
}
