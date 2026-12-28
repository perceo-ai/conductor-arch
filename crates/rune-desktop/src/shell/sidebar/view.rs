//! Draws the sidebar from its model.

use std::collections::BTreeSet;

use rune::{El, Tx};
use rune_kit::shell::{Sidebar, SidebarRow};

use super::handoff::{self, Handoff};
use super::heading::{self, Heading, Level};
use super::model::{Empty, SidebarInput, SidebarModel};
use super::{machine, repository, rows};
use super::{section, selection, several};
use crate::commands::{self, CommandId};
use crate::state::{AppState, Connection, Route};
use crate::strings::{self, sidebar as copy};
use crate::theme::typography;
use crate::ui::{self, Ui, icons};

/// The key of the Archductors section, as saved in `collapsed_sections`.
const ARCHDUCTORS_KEY: &str = "archductors";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let remembered = app.prefs.view(&app.daemon.identity());
    let model = SidebarModel::build(SidebarInput::of(app));
    let collapsed = &remembered.collapsed_sections;
    let route = app.nav.current();
    let sidebar = Sidebar::new()
        .label(copy::LABEL)
        .header(machine::view(app, ui))
        .header(rows::page(
            ui,
            route,
            Route::Dashboard,
            copy::DASHBOARD,
            &icons::LAYOUT_DASHBOARD,
        ))
        .header(rows::page(
            ui,
            route,
            Route::Attention,
            copy::ATTENTION,
            &icons::ALERT_CIRCLE,
        ))
        .header(rows::page(
            ui,
            route,
            Route::History,
            copy::HISTORY,
            &icons::HISTORY,
        ))
        .header(search(app, ui))
        .child(archductors(&model, collapsed, ui))
        .child(heading::alone(
            Heading::new(copy::WORKSPACES, Level::Section)
                .action(add(
                    ui,
                    copy::ADD_REPOSITORY,
                    handoff::ADD_REPOSITORY_KEY,
                    Handoff::AddRepository,
                ))
                .build(ui)
                .key("workspaces-heading"),
        ));
    let sidebar = match model.workspaces_empty {
        Some(reason) => sidebar.child(rows::note(ui, workspaces_note(reason), "workspaces-empty")),
        None => sidebar,
    };
    let sidebar = model.sections.iter().fold(sidebar, |sidebar, group| {
        sidebar.child(section::view(app, ui, group, collapsed))
    });
    let sidebar = model.groups.iter().fold(sidebar, |sidebar, group| {
        sidebar.child(repository::section(app, ui, group, collapsed))
    });
    let sidebar = match several::bar(app, ui) {
        Some(bar) => sidebar.footer(bar),
        None => sidebar,
    };
    let sidebar = match notice(app) {
        Some(text) => sidebar.footer(
            ui::label(&text, typography::CAPTION, ui.theme.status.warning)
                .wrap()
                .role("status")
                .key("sidebar-notice"),
        ),
        None => sidebar,
    };
    sidebar
        .footer(rows::page(
            ui,
            route,
            Route::Schedules,
            copy::SCHEDULES,
            &icons::CALENDAR_CLOCK,
        ))
        .footer(rows::page(
            ui,
            route,
            Route::Usage,
            copy::USAGE,
            &icons::GAUGE,
        ))
        .footer(rows::page(
            ui,
            route,
            Route::Achievements,
            copy::ACHIEVEMENTS,
            &icons::TROPHY,
        ))
        .footer(rows::page(
            ui,
            route,
            Route::Settings,
            copy::SETTINGS,
            &icons::SETTINGS,
        ))
        .build(&ui.kit)
        .on_key(selection::key)
}

/// The row that opens the search: a field in the middle of the window over
/// every workspace, Archductor and command. Laid out as the page rows above
/// it are, with the shortcut that does the same at its end.
fn search(app: &AppState, ui: &Ui) -> El {
    let row = SidebarRow::new(copy::SEARCH)
        .icon(&icons::SEARCH)
        .height(ui.theme.density.nav_row)
        .on_select(|app: &mut AppState, tx: &mut Tx| {
            commands::invoke(app, tx, CommandId::OpenPalette);
        });
    let row = match commands::keymap::label(&app.prefs.keymap, CommandId::OpenPalette) {
        Some(keys) => row.detail(keys),
        None => row,
    };
    // A button, not a place: pressing it opens something over the page.
    row.build(&ui.kit).role("button").key("sidebar-search")
}

fn archductors(model: &SidebarModel, collapsed: &BTreeSet<String>, ui: &Ui) -> El {
    let folded = collapsed.contains(ARCHDUCTORS_KEY);
    let rows: Vec<El> = match model.archductors_empty {
        _ if folded => Vec::new(),
        Some(reason) => vec![rows::note(
            ui,
            archductors_note(reason),
            "archductors-empty",
        )],
        None => model
            .archductors
            .iter()
            .map(|row| rows::archductor(ui, row))
            .collect(),
    };
    let heading = Heading::new(copy::ARCHDUCTORS, Level::Section)
        .folds(ARCHDUCTORS_KEY, folded)
        .action(add(
            ui,
            copy::NEW_ARCHDUCTOR,
            "new-archductor",
            Handoff::NewArchductor,
        ))
        .build(ui)
        .key("archductors-heading");
    heading::group(ui, copy::ARCHDUCTORS, Level::Section, heading, rows).key(ARCHDUCTORS_KEY)
}

/// The small "+" at the end of a heading.
fn add(ui: &Ui, label: &str, key: &'static str, opens: Handoff) -> El {
    ui::icon_button(&icons::PLUS, label)
        .on_press(handoff::ask(opens))
        .build(&ui.kit)
        .key(key)
        // Reached with the arrow keys like a row, but not pressed by them.
        .no_focus_follows()
}

const fn archductors_note(reason: Empty) -> &'static str {
    match reason {
        Empty::Loading => copy::LOADING,
        Empty::None => copy::NO_ARCHDUCTORS,
    }
}

const fn workspaces_note(reason: Empty) -> &'static str {
    match reason {
        Empty::Loading => copy::LOADING,
        Empty::None => copy::NO_REPOSITORIES,
    }
}

/// The one line at the foot of the sidebar when something needs saying.
fn notice(app: &AppState) -> Option<String> {
    match &app.connection {
        Connection::Lost(_) if app.daemon.identity().is_local() => {
            Some(strings::connection::LOST.to_owned())
        }
        Connection::Lost(_) => Some(strings::connection::reconnecting_to(&app.daemon.label())),
        Connection::Connecting | Connection::Connected => app.shell.notice.clone(),
    }
}

#[cfg(test)]
mod tests;
