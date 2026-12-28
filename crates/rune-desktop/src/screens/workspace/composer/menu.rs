//! The mention menu: a list hung above the composer while `@` or `/` is
//! being typed. Focus stays in the input; the input names the highlighted
//! row to assistive technology.

use rune::{El, ScrollSpec, Tx, col};
use rune_kit::{Placement, popover};

use super::keys;
use super::mention::{Choice, Kind};
use super::model::{Menu, Target};
use super::update::{Msg, update};
use crate::state::AppState;
use crate::strings::{composer as copy, files};
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui};

/// Draw `menu` into the overlay layer, above the composer's box.
pub fn view(ui: &mut Ui, target: &Target, menu: &Menu) {
    let thread_id = target.thread_id;
    let count = menu.choices.len();
    let rows = menu.choices.iter().enumerate().map(|(index, choice)| {
        row(ui, thread_id, choice, index, count, index == menu.cursor)
    });
    let list = col()
        .key(keys::menu(thread_id))
        .role("listbox")
        .label(match menu.kind {
            Kind::File => copy::FILES_MENU,
            Kind::Command => copy::COMMANDS_MENU,
        })
        .w(size::MENTION_MENU)
        .max_h(size::MENTION_MENU_MAX)
        .padding(space::XS)
        .gap(space::HAIR)
        .scroll(ScrollSpec { stick_bottom: false })
        .children(rows.collect::<Vec<El>>());
    let cut = menu.files_cut.map(|count| {
        ui::label(
            &files::first_searched(count),
            typography::CAPTION,
            ui.theme.text.label,
        )
        .wrap()
        .px(space::LG)
        .py(space::SM)
        .role("status")
        .key(keys::menu_cut(thread_id))
    });
    let body = col().w(size::MENTION_MENU).child(list).children(cut);
    let surface = popover::raised(&ui.kit, body, radius::MD);
    let hung = popover::anchored(
        &ui.kit,
        surface,
        &keys::frame(thread_id),
        Placement::TopStart,
        space::XS,
    );
    ui.overlays.push(hung);
}

fn row(ui: &Ui, thread_id: i64, choice: &Choice, index: usize, count: usize, active: bool) -> El {
    let theme = &ui.theme;
    let line = col()
        .key(keys::menu_row(thread_id, index))
        .role("option")
        .label(copy::menu_row(&choice.title, &choice.detail))
        .a11y_selected(active)
        .position_in_set(index + 1, count)
        .px(space::MD)
        .py(space::XS)
        .radius(radius::SM)
        .hover_fill(theme.overlay.hover.into())
        .on_press(move |app: &mut AppState, tx: &mut Tx| {
            update(app, Msg::MenuPick { thread_id, row: Some(index) });
            // The press took focus from the input; typing carries on there.
            tx.focus(keys::input(thread_id), false);
        })
        .child(ui::label(&choice.title, typography::BODY, theme.text.heading).truncate());
    let line = if choice.detail.is_empty() {
        line
    } else {
        line.child(ui::label(&choice.detail, typography::CAPTION, theme.text.label).truncate())
    };
    if active {
        line.fill(theme.overlay.selected.into())
    } else {
        line
    }
}
