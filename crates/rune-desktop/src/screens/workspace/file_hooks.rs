//! Where the Files panel and the file tab meet the workspace screen: what
//! each of the screen's hooks means for them (PARITY.md WP-16).

use archductor_core::archcar::protocol::ArchcarEvent;

use super::{file_tab, files};
use crate::commands::CommandId;
use crate::state::AppState;

/// Whether `workspace` is the one with focus. Panels only re-read for the
/// workspace a person is actually looking at.
pub(super) fn is_showing(app: &AppState, workspace: &str) -> bool {
    app.nav.workspace() == Some(workspace)
}

pub fn on_enter(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        files::update(app, files::Msg::Show(workspace.clone()));
        file_tab::update(app, file_tab::Msg::Refresh(workspace));
    }
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::WorkspaceGitChanged { workspace } => {
            files::update(app, files::Msg::GitChanged(workspace.clone()));
            // The file tab catches up when its workspace is next shown.
            if is_showing(app, workspace) {
                file_tab::update(app, file_tab::Msg::Refresh(workspace.clone()));
            }
        }
        ArchcarEvent::WorkspaceRenamed {
            old_name, new_name, ..
        } => {
            let state = &mut app.screens.workspace;
            state.files.rename(old_name, new_name);
            state.file_tab.rename(old_name, new_name);
        }
        _ => {}
    }
}

/// File activity may have been among the missed events, so the workspace
/// on screen is read again as if it had been announced.
pub fn on_resync(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        files::update(app, files::Msg::GitChanged(workspace.clone()));
        file_tab::update(app, file_tab::Msg::Refresh(workspace));
    }
}

/// The open file of the workspace with focus, when the save command has
/// something to act on.
#[must_use]
pub fn can_run(app: &AppState, command: CommandId) -> bool {
    command == CommandId::SaveFile
        && app.nav.workspace().is_some_and(|workspace| {
            let tab = app.screens.workspace.file_tab.tab(workspace);
            tab.open.as_ref().is_some_and(file_tab::OpenFile::can_save)
        })
}

pub fn run_command(app: &mut AppState, command: CommandId) {
    if command == CommandId::SaveFile
        && let Some(workspace) = app.nav.workspace().map(str::to_owned)
    {
        file_tab::update(app, file_tab::Msg::Save(workspace));
    }
}
