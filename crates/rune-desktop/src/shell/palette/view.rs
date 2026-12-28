//! Draws the palette: a search field that keeps keyboard focus, and the
//! results under it, with the highlighted one announced through the field.

use rune::{El, Key, KeyEvent, TextHighlight, Tx, col, row};
use rune_kit::{Dialog, Keybind};

use super::{INPUT, LIST, Model, option_key};
use crate::commands::{self, CommandId};
use crate::state::AppState;
use crate::strings::{files, palette as copy};
use crate::theme::{radius, size, space, typography};
use crate::ui::ScrollFaded as _;
use crate::ui::{self, Ui};

pub fn view(app: &AppState, ui: &mut Ui) {
    let open = app.shell.palette.open;
    let (width, height) = size::PALETTE;
    let dialog = Dialog::new("palette", copy::TITLE)
        .open(open)
        .header(false)
        .width(width)
        .height(height)
        .on_close(super::close);
    let dialog = if open {
        let model = Model::build(app);
        // The palette is modal, so the window's own handler for the shortcut
        // that opened it is out of reach; this one closes it again.
        let body = col()
            .grow(1.0)
            .min_h(0.0)
            .child(field(app, ui, &model))
            .child(results(ui, &model))
            .children(model.files_cut.map(|count| files_cut(ui, count)))
            .on_action_id(
                CommandId::OpenPalette.id(),
                |app: &mut AppState, tx: &mut Tx| commands::invoke(app, tx, CommandId::OpenPalette),
            );
        dialog.child(body)
    } else {
        dialog
    };
    dialog.build(&ui.kit, &mut ui.overlays);
}

/// Under the results: some files were not searched.
fn files_cut(ui: &Ui, count: usize) -> El {
    let said = ui::label(
        &files::first_searched(count),
        typography::CAPTION,
        ui.theme.text.label,
    );
    row()
        .px(space::XL)
        .py(space::MD)
        .border_sides(
            [size::BORDER, 0.0, 0.0, 0.0],
            ui.theme.border.hairline.into(),
        )
        .child(said.wrap().role("status").key("palette-files-cut"))
}

fn field(app: &AppState, ui: &Ui, model: &Model) -> El {
    let active = if model.entries.is_empty() {
        String::new()
    } else {
        option_key(model.cursor)
    };
    let input = rune::text_input(&app.shell.palette.query, typography::HEADING.into())
        .single_line()
        .key(INPUT)
        .role("combobox")
        .label(copy::INPUT_LABEL)
        .placeholder(copy::PLACEHOLDER, ui.theme.text.faint.into())
        .color(ui.theme.text.heading.into())
        .expanded(true)
        .controls(LIST)
        .active_descendant(active)
        .h(size::ICON_BUTTON)
        .grow(1.0)
        .on_edit(|app: &mut AppState| &mut app.shell.palette.query)
        .on_key_preview(on_key);
    row()
        .px(space::XL)
        .py(space::LG)
        .border_sides(
            [0.0, 0.0, size::BORDER, 0.0],
            ui.theme.border.hairline.into(),
        )
        .child(input)
}

fn on_key(app: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Down => super::step(app, tx, 1),
        Key::Up => super::step(app, tx, -1),
        Key::Enter => super::run_active(app, tx),
        _ => return false,
    }
    true
}

fn results(ui: &Ui, model: &Model) -> El {
    let list = col()
        .key(LIST)
        .role("listbox")
        .label(copy::RESULTS)
        .grow(1.0)
        .min_h(0.0)
        .padding(space::SM)
        .gap(space::HAIR)
        .scroll_faded();
    if model.entries.is_empty() {
        return list.child(
            ui::label(copy::NO_MATCHES, typography::SMALL, ui.theme.text.faint)
                .px(space::MD)
                .py(space::SM)
                .role("status")
                .key("palette-empty"),
        );
    }
    let count = model.entries.len();
    model
        .entries
        .iter()
        .enumerate()
        .fold(list, |list, (index, entry)| {
            list.child(option(ui, entry, index, count, index == model.cursor))
        })
}

fn option(ui: &Ui, entry: &super::Entry, index: usize, count: usize, active: bool) -> El {
    let theme = &ui.theme;
    let hint = if entry.recent {
        copy::recent(&entry.hint)
    } else {
        entry.hint.clone()
    };
    let marks = entry
        .marks
        .iter()
        .map(|range| TextHighlight::new(range.clone(), theme.accent.wash.into()));
    let line = ui::pressable(theme, row())
        .key(option_key(index))
        .role("option")
        .label(copy::option(&entry.title, &hint))
        .a11y_selected(active)
        .position_in_set(index + 1, count)
        .h(theme.density.row + space::XS)
        .px(space::MD)
        .gap(space::MD)
        .center_y()
        .radius(radius::SM)
        .on_press(move |app: &mut AppState, tx: &mut Tx| super::run(app, tx, index))
        .child(
            ui::line(&entry.title, typography::BODY, theme.text.heading)
                .text_highlights(marks)
                .grow(1.0),
        )
        .child(ui::label(&hint, typography::CAPTION, theme.text.faint));
    let line = match &entry.keys {
        Some(keys) => line.child(Keybind::new(keys).build(&ui.kit)),
        None => line,
    };
    if active {
        line.fill(theme.overlay.selected.into())
    } else {
        line
    }
}
