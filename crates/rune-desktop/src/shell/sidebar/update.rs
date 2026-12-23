//! What the sidebar's menus do: ask first where something is lost, send the
//! request, and say so when the background service refuses.

use archductor_core::archcar::protocol::ArchcarRequest;

use super::ask;
use crate::daemon::{DaemonError, Nearby, Transport};
use crate::state::AppState;
use crate::strings::sidebar_menus as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update as shell;

/// Something chosen from a sidebar menu.
#[derive(Debug, Clone)]
pub enum Msg {
    AskRename(String),
    Rename { workspace: String, new_name: String },
    AskDuplicate { workspace: String, opener: String },
    Duplicate { workspace: String, new_name: String },
    AskArchive(String),
    Archive(String),
    Restore(String),
    AskDelete(String),
    Delete(String),
    AskRemoveRepository(String),
    RemoveRepository(String),
    AskRenameArchductor(i64),
    RenameArchductor { id: i64, name: String },
    SetWatchPaused { id: i64, paused: bool },
    AskDeleteArchductor(i64),
    DeleteArchductor(i64),
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg.clone())
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::AskRename(workspace) => ask::rename(app, &workspace),
        Msg::Rename {
            workspace,
            new_name,
        } => rename(app, workspace, new_name),
        Msg::AskDuplicate { workspace, opener } => ask::duplicate(app, &workspace, &opener),
        Msg::Duplicate {
            workspace,
            new_name,
        } => request(
            app,
            ArchcarRequest::DuplicateWorkspace {
                workspace,
                new_name,
                branch: None,
            },
            copy::DUPLICATE_FAILED,
        ),
        Msg::AskArchive(workspace) => ask::archive(app, &workspace),
        Msg::Archive(workspace) => archive(app, workspace),
        Msg::Restore(workspace) => request(
            app,
            ArchcarRequest::RestoreWorkspace { workspace },
            copy::RESTORE_FAILED,
        ),
        Msg::AskDelete(workspace) => ask::delete(app, &workspace),
        // Deleting is the one request that removes files, and only because
        // the person was told so and agreed.
        Msg::Delete(workspace) => request(
            app,
            ArchcarRequest::DeleteWorkspace {
                workspace,
                remove_worktree: true,
                delete_branch: true,
            },
            copy::DELETE_FAILED,
        ),
        Msg::AskRemoveRepository(repository) => ask::remove_repository(app, &repository),
        Msg::RemoveRepository(repository) => request(
            app,
            ArchcarRequest::RemoveRepository { repository },
            copy::REMOVE_REPOSITORY_FAILED,
        ),
        Msg::AskRenameArchductor(id) => ask::rename_archductor(app, id),
        Msg::RenameArchductor { id, name } => request(
            app,
            ArchcarRequest::RenameArchductor { id, name },
            copy::ARCHDUCTOR_RENAME_FAILED,
        ),
        Msg::SetWatchPaused { id, paused } => request(
            app,
            ArchcarRequest::SetArchductorWatchPaused { id, paused },
            copy::ARCHDUCTOR_WATCH_FAILED,
        ),
        Msg::AskDeleteArchductor(id) => ask::delete_archductor(app, id),
        Msg::DeleteArchductor(id) => request(
            app,
            ArchcarRequest::DeleteArchductor { id },
            copy::ARCHDUCTOR_DELETE_FAILED,
        ),
    }
}

/// Read the saved machines again. Runs beside every inventory read.
pub fn load_machines(app: &mut AppState) {
    app.daemon.clone().run(Transport::machines, |app, outcome| {
        let sidebar = &mut app.shell.sidebar_state;
        match outcome {
            Ok(machines) => {
                let look = !sidebar.looked_nearby || sidebar.machines.len() != machines.len();
                sidebar.machines = machines;
                sidebar.machines_problem = None;
                if look {
                    sidebar.looked_nearby = true;
                    look_nearby(app);
                }
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => sidebar.machines_problem = Some(error.to_string()),
        }
    });
}

/// Look for machines on the person's Tailscale network. Finding none, or
/// having no Tailscale, is the usual case and is not worth a message.
fn look_nearby(app: &mut AppState) {
    app.daemon.clone().run(
        |transport| transport.directory().nearby(),
        |app, outcome: Result<Vec<Nearby>, DaemonError>| {
            if let Ok(found) = outcome {
                app.shell.sidebar_state.nearby = found;
            }
        },
    );
}

/// Send a request whose answer only matters as "it worked": the lists are
/// read again, or a toast says why not.
fn request(app: &mut AppState, request: ArchcarRequest, failed: &'static str) {
    request_then(app, request, failed, |_| {});
}

fn request_then(
    app: &mut AppState,
    request: ArchcarRequest,
    failed: &'static str,
    then: impl FnOnce(&mut AppState) + Send + 'static,
) {
    app.daemon
        .clone()
        .request(request, move |app, outcome| match outcome {
            Ok(_) => {
                then(app);
                shell::update(app, shell::Msg::Refresh);
            }
            // The app moved to another machine; the answer is not for it.
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                overlay::toast(app, Toast::error(failed).detail(&error.to_string()));
            }
        });
}

/// The daemon also announces a rename, but the read that follows this
/// answer may land first, and it would take the old name for a workspace
/// that is gone. So the new name is put in place here; the announcement
/// then finds nothing left to do.
fn rename(app: &mut AppState, workspace: String, new_name: String) {
    if workspace == new_name {
        return;
    }
    let request = ArchcarRequest::RenameWorkspace {
        workspace: workspace.clone(),
        new_name: new_name.clone(),
    };
    request_then(app, request, copy::RENAME_FAILED, move |app| {
        app.inventory.rename_workspace(&workspace, &new_name);
        app.nav.rename_workspace(&workspace, &new_name);
    });
}

fn archive(app: &mut AppState, workspace: String) {
    let request = ArchcarRequest::ArchiveWorkspace {
        workspace: workspace.clone(),
        remove_worktree: false,
    };
    request_then(app, request, copy::ARCHIVE_FAILED, move |app| {
        let undo = workspace.clone();
        let toast = Toast::success(&copy::archived(&workspace))
            .action(copy::RESTORE, send(Msg::Restore(undo)));
        overlay::toast(app, toast);
    });
}

#[cfg(test)]
mod tests;
