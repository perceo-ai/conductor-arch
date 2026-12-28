//! Selecting several workspaces: Command-click adds or removes a row,
//! Shift-click takes every row in between, a plain click or Escape goes
//! back to none. What can be done to them together is in [`super::several`].

use rune::{Key, KeyEvent, Mods, Tx};

use super::model::{SidebarInput, SidebarModel};
use super::repository;
use super::section;
use crate::domain::WorkspaceId;
use crate::screens::workspace::alerts;
use crate::state::{AppState, Route};
use crate::update::{Msg, update};

/// The rows that can be seen, top to bottom: those of open groups. Only
/// they can be selected, so nothing out of sight is ever acted on.
fn visible(app: &AppState) -> Vec<(WorkspaceId, String)> {
    let model = SidebarModel::build(SidebarInput::of(app));
    let folded = &app.prefs.view(&app.daemon.identity()).collapsed_sections;
    let sections = model
        .sections
        .iter()
        .map(|group| (section::key(group.id), &group.rows));
    let repositories = model
        .groups
        .iter()
        .map(|group| (repository::key(&group.name), &group.rows));
    sections
        .chain(repositories)
        .filter(|(key, _)| !folded.contains(key))
        .flat_map(|(_, rows)| rows)
        .map(|row| (row.id, row.name.clone()))
        .collect()
}

/// The selected workspaces that are in sight, top to bottom.
#[must_use]
pub fn selected(app: &AppState) -> Vec<(WorkspaceId, String)> {
    let chosen = &app.shell.sidebar_state.selected;
    if chosen.is_empty() {
        return Vec::new();
    }
    let mut rows = visible(app);
    rows.retain(|(id, _)| chosen.contains(id));
    rows
}

/// The names of the selection when `name` is one of several in it: what a
/// menu opened on that row should act on.
#[must_use]
pub fn several_with(app: &AppState, name: &str) -> Option<Vec<(WorkspaceId, String)>> {
    let selected = selected(app);
    let within = selected.len() > 1 && selected.iter().any(|(_, other)| other == name);
    within.then_some(selected)
}

pub fn clear(app: &mut AppState) {
    let sidebar = &mut app.shell.sidebar_state;
    sidebar.selected.clear();
    sidebar.anchor = None;
}

/// A row was chosen. The arrow keys choose rows too as they pass, so only a
/// pointer adds or removes one.
pub fn choose(app: &mut AppState, id: WorkspaceId, name: &str, mods: Mods, by_pointer: bool) {
    if mods.shift {
        extend(app, id);
    } else if mods.cmd && by_pointer {
        toggle(app, id);
    } else if app.nav.workspace() == Some(name) {
        clear(app);
        alerts::go_to_unread_in(app, name);
    } else {
        clear(app);
        update(
            app,
            Msg::Navigate(Route::Workspace {
                name: name.to_owned(),
            }),
        );
    }
}

/// The workspace on show: the row a first Command-click or Shift-click
/// starts from, as it is the one that looks selected.
fn open(app: &AppState) -> Option<WorkspaceId> {
    let name = app.nav.workspace()?;
    let rows = visible(app);
    rows.iter()
        .find(|(_, other)| other == name)
        .map(|(id, _)| *id)
}

fn toggle(app: &mut AppState, id: WorkspaceId) {
    let start = selected(app).is_empty().then(|| open(app)).flatten();
    let sidebar = &mut app.shell.sidebar_state;
    sidebar.selected.extend(start);
    if !sidebar.selected.remove(&id) {
        sidebar.selected.insert(id);
    }
    sidebar.anchor = Some(id);
}

/// Select from the anchor to `id`, and nothing else.
fn extend(app: &mut AppState, id: WorkspaceId) {
    let rows = visible(app);
    let place = |wanted: WorkspaceId| rows.iter().position(|(id, _)| *id == wanted);
    let Some(to) = place(id) else {
        return;
    };
    let anchor = app
        .shell
        .sidebar_state
        .anchor
        .filter(|id| place(*id).is_some());
    let anchor = anchor.or_else(|| open(app)).unwrap_or(id);
    let from = place(anchor).unwrap_or(to);
    let range = from.min(to)..=from.max(to);
    let sidebar = &mut app.shell.sidebar_state;
    sidebar.anchor = Some(anchor);
    sidebar.selected = rows
        .iter()
        .enumerate()
        .filter(|(index, _)| range.contains(index))
        .map(|(_, (id, _))| *id)
        .collect();
}

/// Escape in the sidebar lets go of the selection.
pub fn key(app: &mut AppState, event: &KeyEvent, _: &mut Tx) -> bool {
    let held = event.key == Key::Escape && !app.shell.sidebar_state.selected.is_empty();
    if held {
        clear(app);
    }
    held
}

#[cfg(test)]
mod tests;
