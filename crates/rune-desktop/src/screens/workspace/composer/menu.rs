//! The mention menu: a list hung above the composer while `@`, `/` or `#`
//! is being typed. Focus stays in the input; the input names the highlighted
//! row to assistive technology.

use rune::{El, Tx, col};
use rune_kit::{Placement, popover};

use super::keys;
use super::document::Chip;
use super::mention::{Choice, Kind, Pick};
use super::model::{Menu, Target};
use super::update::{Msg, update};
use crate::state::AppState;
use crate::strings::{composer as copy, files};
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui};
use crate::ui::ScrollFaded as _;

/// Draw `menu` into the overlay layer, above the composer's box.
pub fn view(ui: &mut Ui, target: &Target, menu: &Menu) {
    let thread_id = target.thread_id;
    let rows = menu.choices.iter().enumerate().map(|(index, choice)| {
        row(ui, thread_id, menu, choice, index)
    });
    let list = col()
        .key(keys::menu(thread_id))
        .role("listbox")
        .label(match menu.kind {
            Kind::File => copy::FILES_MENU,
            Kind::Command => copy::COMMANDS_MENU,
            Kind::PullRequest => copy::PULL_REQUESTS_MENU,
        })
        .w(size::MENTION_MENU)
        .max_h(size::MENTION_MENU_MAX)
        .padding(space::XS)
        .gap(space::HAIR)
        .scroll_faded()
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

fn row(ui: &Ui, thread_id: i64, menu: &Menu, choice: &Choice, index: usize) -> El {
    let (count, active) = (menu.choices.len(), Some(index) == menu.cursor);
    let theme = &ui.theme;
    let line = ui::pressable(theme, col())
        .key(keys::menu_row(thread_id, index))
        .role("option")
        .label(copy::menu_row(&choice.title, &choice.detail))
        .a11y_selected(active)
        .position_in_set(index + 1, count)
        .px(space::MD)
        .py(space::XS)
        .radius(radius::SM)
        .on_press(move |app: &mut AppState, tx: &mut Tx| {
            update(app, Msg::MenuPick { thread_id, row: Some(index) });
            // The press took focus from the input; typing carries on there.
            tx.focus(keys::input(thread_id), false);
        })
        .child(ui::line(&choice.title, typography::BODY, theme.text.heading));
    let line = if choice.detail.is_empty() {
        line
    } else {
        // A file's detail is its path, and the end of a path says most.
        let detail = match choice.pick {
            Pick::Chip(Chip::File { .. }) => ui::path,
            Pick::Chip(_) | Pick::Terminal(_) => ui::line,
        };
        line.child(detail(&choice.detail, typography::CAPTION, theme.text.label))
    };
    if active {
        line.fill(theme.overlay.selected.into())
    } else {
        line
    }
}
