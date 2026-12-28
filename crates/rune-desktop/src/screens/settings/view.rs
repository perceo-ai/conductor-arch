//! The settings frame: the section list with its search field, and the
//! open section or the search results beside it.

use rune::{Current, Cx, El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use rune_kit::shell::SidebarRow;

use super::{Msg, Section, advanced, appearance, general, machines, repository, search, send, update};
use crate::screens::host_setup;
use crate::state::{AppState, Route};
use crate::strings::settings as copy;
use crate::theme::{size, space};
use crate::ui::{self, PageHeader, Ui, icons};
use crate::ui::ScrollFaded as _;
use crate::update as shell;

pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
    let state = &app.screens.settings;
    let query = state.search.text.trim();
    let page = if query.is_empty() {
        section(app, cx, ui, state.section)
    } else {
        col()
            .w_full()
            .gap(space::XL)
            .child(PageHeader::new(copy::RESULTS).build(ui))
            .child(search::results(ui, query))
    };
    let (pad_x, pad_y) = ui.theme.density.page_padding;
    row()
        .w_full()
        .h_full()
        .child(sections(app, ui))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .scroll_faded()
                .child(
                    col()
                        .w_full()
                        .max_w(size::SETTINGS_PAGE)
                        .px(pad_x)
                        .py(pad_y)
                        .child(page),
                )
                .key("settings-page"),
        )
        .key("settings")
}

/// The section list. It is the screen's navigation: the open section is
/// marked as the current page.
fn sections(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.settings;
    let theme = &ui.theme;
    let searching = !state.search.text.trim().is_empty();
    let rows = Section::ALL.into_iter().map(|section| {
        let current = !searching && state.section == section;
        let built = SidebarRow::new(section.title())
            .icon(section.icon())
            .height(theme.density.nav_row)
            .selected(current)
            .on_select(move |app: &mut AppState, _: &mut Tx| update(app, Msg::Show(section)))
            .build(&ui.kit)
            .key(section.key());
        if current {
            built.current(Current::Page)
        } else {
            built
        }
    });
    col()
        .w(size::SETTINGS_RAIL)
        .h_full()
        .padding(space::MD)
        .gap(space::MD)
        .fill(theme.surface.panel.into())
        .child(search_field(app, ui))
        .child(
            col()
                .w_full()
                .role("list")
                .children(rows.collect::<Vec<El>>()),
        )
        .role("navigation")
        .label(copy::SECTIONS)
        .key("settings-sections")
}

fn search_field(app: &AppState, ui: &Ui) -> El {
    let search = &app.screens.settings.search;
    let input = TextInput::new(search)
        .label(copy::SEARCH_LABEL)
        .placeholder(copy::SEARCH_PLACEHOLDER)
        .leading_icon(&icons::SEARCH)
        .width(None)
        .on_edit(|app: &mut AppState| &mut app.screens.settings.search);
    let input = if search.text.is_empty() {
        input
    } else {
        input.trailing(
            ui::icon_button(&icons::X, copy::CLEAR_SEARCH)
                .on_press(send(Msg::ClearSearch))
                .build(&ui.kit)
                .key("settings-search-clear"),
        )
    };
    input.build(&ui.kit).key("settings-search")
}

fn section(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui, section: Section) -> El {
    match section {
        Section::General => general::view(app, ui),
        Section::Repository => repository::view(app, cx, ui),
        // The app's own update check and repair, then the machine's updates.
        Section::Advanced => col()
            .w_full()
            .gap(space::XL)
            .child(advanced::view(app, ui))
            .child(host_setup::daemon_update::view(app, ui)),
        Section::Appearance => appearance::view(app, ui),
        // The saved machines, then what keeps the one in use running.
        Section::Machines => col()
            .w_full()
            .gap(space::XXL)
            .child(machines::page(app, ui))
            .child(host_cards(app, ui, host_setup::Section::Machine)),
        Section::Agents => hosted(app, ui, section, host_setup::Section::Agents),
        Section::Usage => {
            let page = row().child(
                Button::new(copy::OPEN_USAGE)
                    .variant(ButtonVariant::Outline)
                    .on_press(|app: &mut AppState| shell::update(app, shell::Msg::Navigate(Route::Usage)))
                    .build(&ui.kit)
                    .key("settings-open-usage"),
            );
            hosted(app, ui, section, host_setup::Section::Usage).child(page)
        }
    }
}

/// A section made of host setup's cards under this screen's heading.
fn hosted(app: &AppState, ui: &mut Ui, section: Section, cards: host_setup::Section) -> El {
    col()
        .w_full()
        .gap(space::XL)
        .child(PageHeader::new(section.title()).build(ui))
        .child(host_cards(app, ui, cards))
}

fn host_cards(app: &AppState, ui: &mut Ui, section: host_setup::Section) -> El {
    col()
        .w_full()
        .gap(space::XL)
        .children(host_setup::cards(app, ui, section))
        .key(section.key())
}
