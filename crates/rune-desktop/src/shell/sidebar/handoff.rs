//! Doors from the sidebar into the parts of the app that other modules own:
//! the repository and workspace dialogs, the Archductor dialogs, the saved
//! machines, and the workspace panes. Each control is drawn in the sidebar
//! and asks through [`open`], so the sidebar's views never reach into
//! another screen themselves.

use super::{ask, repository};
use crate::daemon::DaemonId;
use crate::screens::dialogs::{self, Dialog};
use crate::screens::settings::machines;
use crate::screens::{archductor, workspace};
use crate::settings::SplitDirection;
use crate::state::AppState;

/// The sidebar button that opens the new-Archductor dialog.
const NEW_ARCHDUCTOR_KEY: &str = "new-archductor";
/// The sidebar button that opens the add-repository dialog. Not the bare
/// "add-repository": that is the dialog's own key.
pub const ADD_REPOSITORY_KEY: &str = "sidebar-add-repository";

/// Something the sidebar asks another part of the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handoff {
    /// The add-repository dialog.
    AddRepository,
    /// The new-workspace dialog, for this repository.
    NewWorkspace { repository: String },
    /// The workspace-actions dialog: branches, linked folders, default agent.
    /// `opener` is the key that asked, which gets focus back.
    WorkspaceActions { workspace: String, opener: String },
    /// The new-Archductor dialog.
    NewArchductor,
    /// The target editor of this Archductor.
    EditTargets { archductor: i64 },
    /// The add-machine dialog.
    AddMachine,
    /// This workspace in a new pane beside the current one.
    OpenInSplit {
        workspace: String,
        direction: SplitDirection,
    },
    /// Move this workspace to a saved machine, by its id. Asks first.
    Transfer { workspace: String, machine: String },
    /// Copy this workspace from the connected machine to this computer.
    CopyHere { workspace: String },
}

pub fn open(app: &mut AppState, handoff: Handoff) {
    match handoff {
        Handoff::AddRepository => {
            dialogs::open(app, Dialog::AddRepository, Some(ADD_REPOSITORY_KEY));
        }
        Handoff::NewWorkspace { repository } => {
            let opener = repository::new_workspace_key(&repository);
            dialogs::open(app, Dialog::NewWorkspace { repository }, Some(&opener));
        }
        Handoff::WorkspaceActions { workspace, opener } => {
            dialogs::open(app, Dialog::WorkspaceActions { workspace }, Some(&opener));
        }
        Handoff::NewArchductor => archductor::update(
            app,
            archductor::Msg::OpenCreate {
                opener: Some(NEW_ARCHDUCTOR_KEY.to_owned()),
            },
        ),
        Handoff::EditTargets { archductor: id } => archductor::update(
            app,
            archductor::Msg::OpenWatch {
                archductor: id,
                opener: Some(ask::archductor_key(id)),
            },
        ),
        Handoff::AddMachine => machines::update(app, machines::Msg::OpenAdd),
        Handoff::OpenInSplit {
            workspace: name,
            direction,
        } => workspace::update(app, workspace::Msg::OpenInSplit { name, direction }),
        Handoff::Transfer { workspace, machine } => {
            // The label is what the question names; a machine forgotten
            // since the menu opened has none, and nothing to move to.
            let saved = &app.shell.sidebar_state.machines;
            let Some(label) = saved
                .iter()
                .find(|saved| saved.id == machine)
                .map(|saved| saved.label.clone())
            else {
                return;
            };
            machines::ask_move(app, &workspace, DaemonId::Saved(machine), &label);
        }
        Handoff::CopyHere { workspace } => machines::copy_here(app, &workspace),
    }
}

/// A handler that asks for `handoff`.
pub fn ask(handoff: Handoff) -> impl Fn(&mut AppState) + 'static {
    move |app| open(app, handoff.clone())
}

#[cfg(test)]
mod tests;
