//! Draws History: header, the filter, and the list.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::model::{self, Row};
use super::state::Filter;
use super::update::{Msg, update};
use crate::state::{AppState, Load, Route};
use crate::strings::{self, history as copy, workspaces};
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, PageHeader, Segments, Ui, icons, label, workspace_menu};
use crate::ui::ScrollFaded as _;

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let filter = app.screens.history.filter;
    let header = PageHeader::new(copy::TITLE).detail(copy::DETAIL).build(ui);
    let filters = Filter::ALL
        .iter()
        .fold(Segments::new("history-filter", copy::FILTER), |control, filter| {
            control.option(filter.title())
        })
        .selected(filter.index())
        .build(ui, |app, index| {
            if let Some(filter) = Filter::ALL.get(index) {
                update(app, Msg::Show(*filter));
            }
        });
    let rows = model::rows(&app.inventory, filter);
    let body = if rows.is_empty() {
        empty(app, ui, filter)
    } else {
        let rows: Vec<El> = rows.iter().map(|one| item(app, ui, one)).collect();
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(space::SM)
            .scroll_faded()
            .role("list")
            .label(copy::LIST)
            .children(rows)
            .key("history-list")
    };
    col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(header)
        .child(row().child(filters))
        .child(body)
        .key("history")
}

fn empty(app: &AppState, ui: &Ui, filter: Filter) -> El {
    let (glyph, title, detail) = if *app.inventory.load() == Load::Pending {
        (
            &icons::LOADER_CIRCLE,
            copy::LOADING,
            strings::connection::CONNECTING,
        )
    } else {
        match filter {
            Filter::All => (
                &icons::HISTORY,
                copy::NO_WORKSPACES,
                copy::NO_WORKSPACES_DETAIL,
            ),
            Filter::Active => (&icons::HISTORY, copy::NO_ACTIVE, copy::NO_ACTIVE_DETAIL),
            Filter::Archived => (&icons::HISTORY, copy::NO_ARCHIVED, copy::NO_ARCHIVED_DETAIL),
        }
    };
    ui::empty_state(ui, glyph, title, detail).key("history-empty")
}

/// One workspace: a button that opens it, then what can be done to it.
fn item(app: &AppState, ui: &mut Ui, one: &Row) -> El {
    let theme = ui.theme;
    let key = format!("history-row-{}", one.name);
    let meta = copy::meta(&one.repository, &one.branch, one.stage);
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(space::HAIR)
        .child(ui::line(&one.title, typography::BODY_STRONG, theme.text.heading)
                .key(format!("history-title-{}", one.name)))
        .child(ui::line(&meta, typography::SMALL, theme.text.label));
    let name = one.name.clone();
    let opens = row()
        .grow(1.0)
        .shrink()
        .items_center()
        .gap(space::LG)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::MD)
        // No label of its own: the name is the text on the row, so what is
        // read out is what is seen. Return opens it.
        .role("button")
        .description(meta.clone())
        .focusable(true)
        .on_press(move |app: &mut AppState| {
            crate::update::update(
                app,
                crate::update::Msg::Navigate(Route::Workspace { name: name.clone() }),
            );
        })
        .child(ui::stage_dot(ui, one.stage))
        .child(words);
    let opens = if one.has_diff() {
        opens.child(ui::diff_stat(ui, one.additions, one.deletions))
    } else {
        opens
    };
    let opens = if one.open_todos > 0 {
        opens.child(label(
            &workspaces::todos(one.open_todos),
            typography::SMALL,
            theme.text.label,
        ))
    } else {
        opens
    };
    let opens = opens.child(ui::timestamp(ui, &one.updated_at));
    let opens = ui::split_row::opens(opens, &key);
    let opens = workspace_menu::context(opens, &key, &one.name).key(key.clone());
    let line = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .pr(space::MD)
        .radius(radius::MD)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into());
    let line = ui::split_row::surface(app, &theme, line, &key).child(opens);
    // Restoring is what History is for, so an archived row offers it
    // outright instead of only inside the menu.
    let line = if one.stage.is_archived() {
        let name = one.name.clone();
        line.child(
            Button::new(workspaces::RESTORE)
                .variant(ButtonVariant::Neutral)
                .on_press(move |app: &mut AppState| workspace_menu::restore(app, &name))
                .build(&ui.kit)
                .description(copy::restore(&one.title))
                .key(format!("history-restore-{}", one.name)),
        )
    } else {
        line
    };
    let menu = workspace_menu::button(app, ui, &format!("history-menu-{}", one.name), &one.name);
    line.child(menu)
        .role("listitem")
        .key(format!("history-item-{}", one.name))
}
