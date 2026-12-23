//! The commands that open a repository or workspace dialog, and the ones
//! that act on the workspace on screen as a place: open its folder, open
//! its "Open in" menu, copy its link, put the keyboard in it.

use std::path::PathBuf;

use rune::Tx;

use super::CommandId;
use crate::domain::WorkspaceFacts;
use crate::os::open::{self, LocalAction, Opener};
use crate::screens::dialogs::{self, Dialog};
use crate::screens::workspace::pull_request::model::pull_request_url;
use crate::screens::workspace::{self, PaneMenu};
use crate::shell::sidebar::handoff::ADD_REPOSITORY_KEY;
use crate::state::AppState;
use crate::strings::commands as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// Whether `id` can run now. `None` when it is not one of these commands.
/// `workspace` is the workspace on screen, when the sidebar lists it.
#[must_use]
pub(super) fn available(
    app: &AppState,
    workspace: Option<&WorkspaceFacts>,
    id: CommandId,
) -> Option<bool> {
    Some(match id {
        CommandId::AddRepository => true,
        CommandId::NewWorkspace => repository_for_new_workspace(app, workspace).is_some(),
        CommandId::WorkspaceActions | CommandId::CopyWorkspaceLink | CommandId::FocusWorkspace => {
            workspace.is_some()
        }
        // A folder on another machine cannot be opened on this one.
        CommandId::OpenWorkspaceFolder => workspace.is_some_and(|workspace| {
            !workspace.path.is_empty()
                && open::availability(app, LocalAction::OpenPath).is_available()
        }),
        // The menu is drawn only when it has somewhere to offer: the
        // workspace's folder, in the file manager and each editor, or its
        // pull request.
        CommandId::OpenWorkspaceIn => {
            workspace.is_some_and(|workspace| workspace::has_open_menu(app, workspace))
        }
        _ => return None,
    })
}

/// Run `id` for the workspace on screen. Returns whether it was one of
/// these commands.
pub(super) fn perform(
    app: &mut AppState,
    tx: &mut Tx,
    workspace: Option<WorkspaceFacts>,
    id: CommandId,
) -> bool {
    match (id, workspace) {
        (CommandId::AddRepository, _) => {
            dialogs::open(app, Dialog::AddRepository, Some(ADD_REPOSITORY_KEY));
        }
        (CommandId::NewWorkspace, workspace) => {
            if let Some(repository) = repository_for_new_workspace(app, workspace.as_ref()) {
                dialogs::open(app, Dialog::NewWorkspace { repository }, None);
            }
        }
        (CommandId::WorkspaceActions, Some(workspace)) => {
            let workspace = workspace.name;
            dialogs::open(app, Dialog::WorkspaceActions { workspace }, None);
        }
        (CommandId::OpenWorkspaceFolder, Some(workspace)) => {
            open::open_path(app, PathBuf::from(workspace.path), Opener::FileManager);
        }
        (CommandId::OpenWorkspaceIn, Some(workspace)) => {
            let menu = PaneMenu::OpenIn(workspace.id);
            workspace::update(app, workspace::Msg::ToggleMenu(menu));
        }
        (CommandId::CopyWorkspaceLink, Some(workspace)) => {
            let link = pull_request_url(app, &workspace.name).map(str::to_owned);
            let copied = match link {
                Some(_) => copy::PULL_REQUEST_LINK_COPIED,
                None => copy::WORKSPACE_PATH_COPIED,
            };
            tx.copy(link.unwrap_or(workspace.path));
            overlay::toast(app, Toast::success(copied));
        }
        (CommandId::FocusWorkspace, Some(workspace)) => {
            tx.focus(workspace::pane_key(workspace.id), true);
        }
        (
            CommandId::WorkspaceActions
            | CommandId::OpenWorkspaceFolder
            | CommandId::OpenWorkspaceIn
            | CommandId::CopyWorkspaceLink
            | CommandId::FocusWorkspace,
            None,
        ) => {}
        _ => return false,
    }
    true
}

/// The repository a new workspace starts in: the one of the workspace on
/// screen, otherwise the first the daemon lists.
fn repository_for_new_workspace(
    app: &AppState,
    workspace: Option<&WorkspaceFacts>,
) -> Option<String> {
    let listed = app.inventory.repositories();
    workspace
        .map(|workspace| workspace.repository.as_str())
        .filter(|name| listed.iter().any(|repository| repository.name == *name))
        .or_else(|| listed.first().map(|repository| repository.name.as_str()))
        .map(str::to_owned)
}
