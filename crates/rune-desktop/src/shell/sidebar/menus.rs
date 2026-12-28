//! What the menus on sidebar rows offer. The same entries serve a
//! right-click, the Menu key, and the button on a repository's heading, and
//! are public so another page that lists workspaces can offer them too.

use std::path::PathBuf;

use super::handoff::{self, Handoff};
use super::update::{Msg, send};
use super::{arrange, ask, selection, several};
use crate::daemon::DaemonId;
use crate::os::open::{self, PathKind};
use crate::settings::SplitDirection;
use crate::state::{AppState, Route};
use crate::strings::sidebar_menus as copy;
use crate::ui::icons;
use crate::ui::menu::{Entry, Item};
use crate::update as shell;

/// Everything that can be done to a workspace from its row, or to every
/// selected one when the row is among several.
#[must_use]
pub fn workspace(app: &AppState, name: &str) -> Vec<Entry> {
    let Some(facts) = app.inventory.workspace(name) else {
        return Vec::new();
    };
    if let Some(several) = selection::several_with(app, name) {
        return several::menu(app, &several);
    }
    let id = facts.id;
    let pinned = app
        .prefs
        .view(&app.daemon.identity())
        .pinned_workspaces
        .contains(&facts.id);
    let route = Route::Workspace {
        name: name.to_owned(),
    };
    // Dialogs opened from here give focus back to the row.
    let opener = ask::workspace_key(name);
    let mut entries: Vec<Entry> =
        vec![Item::new("open", copy::OPEN, shell::send(shell::Msg::Navigate(route))).into()];
    entries.extend(splits(name));
    entries.extend([
        Entry::Separator,
        Item::new(
            "pin",
            if pinned { copy::UNPIN } else { copy::PIN },
            shell::send(shell::Msg::TogglePin(name.to_owned())),
        )
        .icon(&icons::ARROW_UP)
        .into(),
        Item::new(
            "rename",
            copy::RENAME,
            send(Msg::AskRename(name.to_owned())),
        )
        .icon(&icons::PENCIL)
        .into(),
        arrange::item(app, id),
    ]);
    entries.extend(places(app, name, &opener));
    entries.extend([
        Entry::Separator,
        Item::new(
            "archive",
            copy::ARCHIVE,
            send(Msg::Archive(name.to_owned())),
        )
        .into(),
        Item::new(
            "delete",
            copy::DELETE,
            send(Msg::AskDelete(name.to_owned())),
        )
        .destructive()
        .into(),
        Entry::Separator,
        more_actions(name, &opener),
    ]);
    entries
}

/// "Open in split right" and "Open in split down" for a workspace.
#[must_use]
pub fn splits(name: &str) -> Vec<Entry> {
    let split = |direction| {
        handoff::ask(Handoff::OpenInSplit {
            workspace: name.to_owned(),
            direction,
        })
    };
    vec![
        Item::new(
            "split-right",
            copy::OPEN_SPLIT_RIGHT,
            split(SplitDirection::Right),
        )
        .icon(&icons::PANEL_RIGHT)
        .into(),
        Item::new(
            "split-down",
            copy::OPEN_SPLIT_DOWN,
            split(SplitDirection::Down),
        )
        .into(),
    ]
}

/// Where a workspace can be copied or taken: a duplicate, the file manager
/// and editors, and other machines. Empty when the workspace is gone.
/// `opener` is the key the duplicate prompt gives focus back to.
#[must_use]
pub fn places(app: &AppState, name: &str, opener: &str) -> Vec<Entry> {
    let Some(facts) = app.inventory.workspace(name) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = vec![
        Item::new(
            "duplicate",
            copy::DUPLICATE,
            send(Msg::AskDuplicate {
                workspace: name.to_owned(),
                opener: opener.to_owned(),
            }),
        )
        .into(),
    ];
    entries.extend(open_in(app, &facts.path));
    entries.extend(machines(app, name));
    entries
}

/// "More actions…", which opens the Workspace actions dialog. `opener` is
/// the key the dialog gives focus back to.
#[must_use]
pub fn more_actions(name: &str, opener: &str) -> Entry {
    Item::new(
        "more",
        copy::MORE_ACTIONS,
        handoff::ask(Handoff::WorkspaceActions {
            workspace: name.to_owned(),
            opener: opener.to_owned(),
        }),
    )
    .into()
}

/// Everything that can be done to a repository from its heading.
/// `collapsed` is whether its rows are folded away right now.
#[must_use]
pub fn repository(app: &AppState, name: &str, section: &str, collapsed: bool) -> Vec<Entry> {
    let Some(facts) = app
        .inventory
        .repositories()
        .iter()
        .find(|repository| repository.name == name)
    else {
        return Vec::new();
    };
    let new_workspace = Handoff::NewWorkspace {
        repository: name.to_owned(),
    };
    let mut entries: Vec<Entry> = vec![
        Item::new(
            "new-workspace",
            copy::NEW_WORKSPACE,
            handoff::ask(new_workspace),
        )
        .icon(&icons::PLUS)
        .into(),
        // The heading folds on a click; this is the same thing for a
        // keyboard, which cannot reach the heading itself.
        Item::new(
            "fold",
            if collapsed {
                copy::EXPAND
            } else {
                copy::COLLAPSE
            },
            shell::send(shell::Msg::ToggleSection(section.to_owned())),
        )
        .into(),
    ];
    entries.extend(open_in(app, &facts.root_path));
    entries.extend([
        Entry::Separator,
        Item::new(
            "remove",
            copy::REMOVE_REPOSITORY,
            send(Msg::AskRemoveRepository(name.to_owned())),
        )
        .destructive()
        .into(),
    ]);
    entries
}

/// Everything that can be done to an Archductor from its row.
#[must_use]
pub fn archductor(app: &AppState, id: i64) -> Vec<Entry> {
    let Some(facts) = app.inventory.archductor(id) else {
        return Vec::new();
    };
    let paused = facts.watch_paused;
    let route = Route::Archductor { id };
    vec![
        Item::new("open", copy::OPEN, shell::send(shell::Msg::Navigate(route))).into(),
        Item::new("rename", copy::RENAME, send(Msg::AskRenameArchductor(id)))
            .icon(&icons::PENCIL)
            .into(),
        Item::new(
            "targets",
            copy::EDIT_TARGETS,
            handoff::ask(Handoff::EditTargets { archductor: id }),
        )
        .into(),
        Item::new(
            "watch",
            if paused {
                copy::RESUME_WATCH
            } else {
                copy::PAUSE_WATCH
            },
            send(Msg::SetWatchPaused {
                id,
                paused: !paused,
            }),
        )
        .icon(&icons::EYE)
        .into(),
        Entry::Separator,
        Item::new("delete", copy::DELETE, send(Msg::AskDeleteArchductor(id)))
            .destructive()
            .into(),
    ]
}

/// The file manager and each editor, for a folder. While the folder is on
/// another machine they are listed but cannot be chosen.
fn open_in(app: &AppState, folder: &str) -> Vec<Entry> {
    if folder.is_empty() {
        return Vec::new();
    }
    let items = open::entries(app, PathKind::Folder)
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let path = PathBuf::from(folder);
            let opener = entry.opener;
            Item::new(&format!("open-in-{index}"), &entry.label, move |app| {
                open::open_path(app, path.clone(), opener);
            })
            .disabled(!entry.availability.is_available())
            .into()
        });
    std::iter::once(Entry::Separator).chain(items).collect()
}

/// Where else the workspace can go: each machine other than the one it is
/// on, and this computer when it is on another one.
fn machines(app: &AppState, workspace: &str) -> Vec<Entry> {
    let current = app.daemon.identity();
    let transfer = |machine: &str| {
        handoff::ask(Handoff::Transfer {
            workspace: workspace.to_owned(),
            machine: machine.to_owned(),
        })
    };
    let here = (!current.is_local()).then(|| {
        Item::new(
            "copy-here",
            copy::COPY_HERE,
            handoff::ask(Handoff::CopyHere {
                workspace: workspace.to_owned(),
            }),
        )
        .into()
    });
    let others = app
        .shell
        .sidebar_state
        .machines
        .iter()
        .filter(|machine| current != DaemonId::Saved(machine.id.clone()))
        .map(|machine| {
            Item::new(
                &format!("transfer-{}", machine.id),
                &copy::transfer_to(&machine.label),
                transfer(&machine.id),
            )
            .into()
        });
    let items: Vec<Entry> = here.into_iter().chain(others).collect();
    if items.is_empty() {
        return items;
    }
    [Entry::Separator, Entry::Heading(copy::TRANSFER.to_owned())]
        .into_iter()
        .chain(items)
        .collect()
}
