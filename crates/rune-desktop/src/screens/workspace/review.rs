//! Where the Changes panel and the diff viewer sit inside a pane.
//!
//! Changes is a workbench panel (`workbench::registry`). A file chosen
//! there opens in the file tab, on its diff in the list's scope. A commit
//! has no tab: once opened it takes the chat panel's place until closed,
//! as in the Electron app.

use rune::El;

use super::{changes, diff_viewer, file_tab};
use crate::state::AppState;
use crate::ui::Ui;

/// The diff viewer standing alone, when this workspace has a commit open.
/// A file's diff is the Diff view of its file tab.
pub fn center(app: &AppState, ui: &mut Ui, workspace: &str) -> Option<El> {
    commit_open(app, workspace).then(|| diff_viewer::view(app, ui, workspace))
}

/// Whether a commit is open over `workspace`'s chat panel.
#[must_use]
pub fn commit_open(app: &AppState, workspace: &str) -> bool {
    let viewer = app.screens.workspace.diff_viewer.viewer(workspace);
    matches!(viewer.target, Some(diff_viewer::Target::Commit { .. }))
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

/// The workspace on screen is being shown, or shown again. Its git news
/// was not followed while it was away, so an open file's diff is read again.
pub fn enter(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        changes::update(app, changes::Msg::Show(workspace.clone()));
        diff_viewer::update(app, diff_viewer::Msg::GitChanged(workspace.clone()));
        file_tab::update(app, file_tab::Msg::CommentsChanged(workspace));
    }
}

/// Events were missed, and git activity may have been among them: read the
/// workspace on screen again as if it had been announced.
pub fn resync(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        changes::update(app, changes::Msg::GitChanged(workspace.clone()));
        diff_viewer::update(app, diff_viewer::Msg::GitChanged(workspace.clone()));
        file_tab::update(app, file_tab::Msg::CommentsChanged(workspace));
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
        // An agent left or settled one, or someone did on another screen.
        ArchcarEvent::ReviewCommentsChanged { workspace } if is_showing(app, workspace) => {
            changes::update(app, changes::Msg::CommentsMoved(workspace.clone()));
            file_tab::update(app, file_tab::Msg::CommentsChanged(workspace.clone()));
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
