//! Where the Changes panel and the diff viewer sit inside a pane.
//!
//! Changes is a workbench panel (`workbench::registry`). The diff viewer has
//! no panel of its own in the layout, so a diff, once opened, takes the
//! chat's place until it is closed: an interim choice, for the owner and the
//! workbench to settle.

use rune::El;

use super::{changes, diff_viewer};
use crate::state::AppState;
use crate::ui::Ui;

/// The diff viewer, when this workspace has a file or commit open.
pub fn center(app: &AppState, ui: &mut Ui, workspace: &str) -> Option<El> {
    let viewer = app.screens.workspace.diff_viewer.viewer(workspace);
    viewer
        .target
        .is_some()
        .then(|| diff_viewer::view(app, ui, workspace))
}

/// The Changes panel, as the body of its workbench panel.
pub fn changes(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    changes::view(app, ui, workspace).w_full()
}

/// Whether `workspace` is the one whose panels are on screen: the pane with
/// focus. Reading a workspace's changes tells the daemon it has been looked
/// at, so panels only re-read for the workspace a person is looking at.
pub fn is_showing(app: &AppState, workspace: &str) -> bool {
    app.nav.workspace() == Some(workspace)
}

/// The workspace on screen is being shown, or shown again.
pub fn enter(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        changes::update(app, changes::Msg::Show(workspace));
    }
}

/// Events were missed, and git activity may have been among them: read the
/// workspace on screen again as if it had been announced.
pub fn resync(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        changes::update(app, changes::Msg::GitChanged(workspace.clone()));
        diff_viewer::update(app, diff_viewer::Msg::GitChanged(workspace));
    }
}

pub fn on_daemon_event(
    app: &mut AppState,
    event: &archductor_core::archcar::protocol::ArchcarEvent,
) {
    use archductor_core::archcar::protocol::ArchcarEvent;
    match event {
        ArchcarEvent::WorkspaceGitChanged { workspace } => {
            changes::update(app, changes::Msg::GitChanged(workspace.clone()));
            diff_viewer::update(app, diff_viewer::Msg::GitChanged(workspace.clone()));
        }
        ArchcarEvent::WorkspaceRenamed {
            old_name, new_name, ..
        } => {
            let state = &mut app.screens.workspace;
            state.changes.rename(old_name, new_name);
            state.diff_viewer.rename(old_name, new_name);
        }
        _ => {}
    }
}
