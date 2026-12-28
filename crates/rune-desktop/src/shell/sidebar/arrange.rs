//! Arranging the sidebar: dragging rows into an order, and filing them in
//! sections of the person's own. Everything a drag does is in a menu too,
//! so it can be done from the keyboard.
//!
//! What is remembered, and how an order is kept, is
//! [`crate::settings::DaemonView`]; the drop targets are [`super::drag`]. Nothing here is sent to the service:
//! like pins, the arrangement belongs to this device.

use super::model::{SidebarInput, SidebarModel, WorkspaceRow};
use super::selection;
use crate::domain::WorkspaceId;
use crate::settings::{DaemonView, SectionId};
use crate::state::AppState;
use crate::strings::sidebar_arrange as copy;
use crate::ui::menu::{Entry, Item};
use crate::ui::prompt::Prompt;
use crate::ui::{icons, overlay};
use crate::update::save_prefs;

/// Where a dragged row would land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landing {
    /// Above a row, or below it.
    Beside { row: WorkspaceId, below: bool },
    /// At the top of a section.
    Section(SectionId),
    /// Back under its repository.
    Repository(String),
}

/// Something done to the arrangement.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A drag moved onto a target, or left the one it was on.
    Hover(Option<Landing>),
    /// The workspace of this name was dropped there.
    Drop(String, Landing),
    /// File workspaces in a section, or put them back.
    File(Vec<WorkspaceId>, Option<SectionId>),
    /// Move a row one place up or down in its group.
    Step {
        row: WorkspaceId,
        up: bool,
    },
    /// Ask for a name, then make a section holding these.
    AskSection(Vec<WorkspaceId>),
    AskRenameSection(SectionId),
    MoveSection {
        section: SectionId,
        up: bool,
    },
    RemoveSection(SectionId),
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg.clone())
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Hover(landing) => app.shell.sidebar_state.landing = landing,
        Msg::Drop(name, landing) => {
            app.shell.sidebar_state.landing = None;
            land(app, &name, &landing);
        }
        Msg::File(workspaces, section) => change(app, |view| view.file(&workspaces, section)),
        Msg::Step { row, up } => step(app, row, up),
        Msg::AskSection(workspaces) => ask_section(app, workspaces),
        Msg::AskRenameSection(section) => ask_rename(app, section),
        Msg::MoveSection { section, up } => change(app, |view| view.move_section(section, up)),
        Msg::RemoveSection(section) => change(app, |view| view.remove_section(section)),
    }
}

/// Change what is remembered about this machine's sidebar, and save it.
fn change(app: &mut AppState, change: impl FnOnce(&mut DaemonView)) {
    let daemon = app.daemon.identity();
    change(app.prefs.view_mut(&daemon));
    save_prefs(app);
}

/// Whether the row of `workspace` may be dropped there. Under a repository
/// only its own workspaces can go; a section takes any. Pinned rows stay
/// above the others of their group, so there is no place across that border.
pub fn accepts(app: &AppState, workspace: &str, landing: &Landing) -> bool {
    let Some(facts) = app.inventory.workspace(workspace) else {
        return false;
    };
    match landing {
        Landing::Section(_) => true,
        Landing::Repository(repository) => facts.repository == *repository,
        Landing::Beside { row, .. } => {
            let view = app.prefs.view(&app.daemon.identity());
            let beside = app.inventory.workspaces();
            let same_group = view.section_of(facts.id) == view.section_of(*row);
            facts.id != *row
                && !(same_group
                    && view.pinned_workspaces.contains(&facts.id)
                        != view.pinned_workspaces.contains(row))
                && (view.section_of(*row).is_some()
                    || beside
                        .iter()
                        .any(|other| other.id == *row && other.repository == facts.repository))
        }
    }
}

/// The workspaces a drag of `name` moves: every selected one when it is
/// among them. Those that cannot go to `landing` stay where they are.
fn moved(app: &AppState, name: &str, landing: &Landing) -> Vec<WorkspaceId> {
    let Some(dragged) = app.inventory.workspace(name).map(|facts| facts.id) else {
        return Vec::new();
    };
    let selected = selection::selected(app);
    if !selected.iter().any(|(id, _)| *id == dragged) {
        return vec![dragged];
    }
    selected
        .into_iter()
        // The row it lands beside may be one of those that move.
        .filter(|(id, name)| {
            *id == dragged || beside_itself(landing, *id) || accepts(app, name, landing)
        })
        .map(|(id, _)| id)
        .collect()
}

fn beside_itself(landing: &Landing, id: WorkspaceId) -> bool {
    matches!(landing, Landing::Beside { row, .. } if *row == id)
}

fn land(app: &mut AppState, name: &str, landing: &Landing) {
    if !accepts(app, name, landing) {
        return;
    }
    let moved = moved(app, name, landing);
    match landing {
        Landing::Section(section) => {
            let rows = section_rows(app, *section);
            change(app, |view| {
                view.file(&moved, Some(*section));
                view.place(&rows, &moved, 0);
            });
        }
        Landing::Repository(_) => change(app, |view| view.file(&moved, None)),
        Landing::Beside { row, below } => {
            let rows = group_rows(app, *row);
            let Some(at) = rows.iter().position(|id| id == row) else {
                return;
            };
            change(app, |view| {
                let section = view.section_of(*row);
                view.file(&moved, section);
                view.place(&rows, &moved, at + usize::from(*below));
            });
        }
    }
}

fn group_rows(app: &AppState, row: WorkspaceId) -> Vec<WorkspaceId> {
    let model = SidebarModel::build(SidebarInput::of(app));
    model.group_of(row).iter().map(|row| row.id).collect()
}

fn section_rows(app: &AppState, section: SectionId) -> Vec<WorkspaceId> {
    let model = SidebarModel::build(SidebarInput::of(app));
    let group = model.sections.iter().find(|group| group.id == section);
    group.map_or_else(Vec::new, |group| {
        group.rows.iter().map(|row| row.id).collect()
    })
}

/// Where `row` goes one place up or down: the index to place it at. Pinned
/// rows stay above the others, so a step never crosses between them.
fn step_to(rows: &[WorkspaceRow], row: WorkspaceId, up: bool) -> Option<usize> {
    let from = rows.iter().position(|other| other.id == row)?;
    let neighbour = if up { from.checked_sub(1)? } else { from + 1 };
    let same = rows.get(neighbour)?.pinned == rows.get(from)?.pinned;
    same.then_some(if up { neighbour } else { neighbour + 1 })
}

fn step(app: &mut AppState, row: WorkspaceId, up: bool) {
    let model = SidebarModel::build(SidebarInput::of(app));
    let group = model.group_of(row);
    let Some(to) = step_to(group, row, up) else {
        return;
    };
    let rows: Vec<WorkspaceId> = group.iter().map(|row| row.id).collect();
    change(app, |view| view.place(&rows, &[row], to));
}

fn ask_section(app: &mut AppState, workspaces: Vec<WorkspaceId>) {
    let prompt = Prompt::input(
        copy::NEW_SECTION_TITLE,
        copy::SECTION_NAME,
        "",
        copy::NEW_SECTION_CONFIRM,
        move |app, name| {
            change(app, |view| {
                let section = view.add_section(name);
                view.file(&workspaces, Some(section));
            });
        },
    );
    overlay::ask(app, prompt);
}

fn ask_rename(app: &mut AppState, section: SectionId) {
    let view = app.prefs.view(&app.daemon.identity());
    let Some(current) = view.sections.iter().find(|it| it.id == section) else {
        return;
    };
    let prompt = Prompt::input(
        copy::RENAME_SECTION_TITLE,
        copy::SECTION_NAME,
        &current.name,
        copy::RENAME_SECTION_CONFIRM,
        move |app, name| change(app, |view| view.rename_section(section, name)),
    );
    overlay::ask(app, prompt);
}

/// "Arrange" in a row's menu: a submenu, so that the menu itself stays
/// short enough for a small window.
pub fn item(app: &AppState, row: WorkspaceId) -> Entry {
    let mut entries = steps(app, row);
    entries.extend(sections(app, &[row]));
    Item::submenu("arrange", copy::ARRANGE, entries).into()
}

/// "Move up" and "Move down" for a row, greyed at the ends of its group.
fn steps(app: &AppState, row: WorkspaceId) -> Vec<Entry> {
    let model = SidebarModel::build(SidebarInput::of(app));
    let group = model.group_of(row);
    let item = |key, label, up| {
        Item::new(key, label, send(Msg::Step { row, up }))
            .disabled(step_to(group, row, up).is_none())
            .into()
    };
    vec![
        item("move-up", copy::MOVE_UP, true),
        item("move-down", copy::MOVE_DOWN, false),
    ]
}

/// Which section to file these workspaces in: each there is, a new one, or
/// back under their repositories.
pub fn sections(app: &AppState, workspaces: &[WorkspaceId]) -> Vec<Entry> {
    let view = app.prefs.view(&app.daemon.identity());
    let within = |section| {
        workspaces
            .iter()
            .all(|id| view.section_of(*id) == Some(section))
    };
    let there = view.sections.iter().map(|section| {
        let key = format!("section-{}", section.id.0);
        let msg = Msg::File(workspaces.to_vec(), Some(section.id));
        Item::new(&key, &section.name, send(msg))
            .checked(within(section.id))
            .into()
    });
    let new = Item::new(
        "new-section",
        copy::NEW_SECTION,
        send(Msg::AskSection(workspaces.to_vec())),
    )
    .icon(&icons::PLUS);
    let filed = workspaces.iter().any(|id| view.section_of(*id).is_some());
    let back = filed.then(|| {
        let msg = Msg::File(workspaces.to_vec(), None);
        Item::new("leave-section", copy::LEAVE_SECTION, send(msg)).into()
    });
    [
        Entry::Separator,
        Entry::Heading(copy::MOVE_TO_SECTION.to_owned()),
    ]
    .into_iter()
    .chain(there)
    .chain([new.into()])
    .chain(back)
    .collect()
}

#[cfg(test)]
mod tests;
