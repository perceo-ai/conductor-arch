//! A workspace: its chats, diff, files and terminal.
//!
//! Built so far: the Files panel and the file tab it opens (PARITY.md
//! WP-16), and the terminal dock (WP-18). The other panels, and the
//! workbench that arranges them, are their own work packages; until the
//! workbench lands, [`view`] lays these out itself.

mod fetch;
pub mod file_tab;
pub mod files;
pub mod terminal;

// Named `tests.rs` so the quality checks read it as test code.
#[cfg(test)]
#[path = "file_host/tests.rs"]
mod file_tests;
#[cfg(test)]
mod tests;
mod view;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::commands::CommandId;
use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

pub use fetch::Fetch;

/// Every panel's state, each keyed by workspace name inside.
#[derive(Default)]
pub struct State {
    pub files: files::State,
    pub file_tab: file_tab::State,
    pub terminal: terminal::State,
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Workspace { .. })
    }

    fn title(app: &AppState) -> String {
        app.nav
            .workspace()
            .map(text::workspace_title)
            .unwrap_or_default()
    }

    fn view(app: &AppState, _cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, ui)
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            files::update(app, files::Msg::Show(workspace.clone()));
            file_tab::update(app, file_tab::Msg::Refresh(workspace.clone()));
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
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
        terminal::on_daemon_event(app, event);
    }

    /// File activity may have been among the missed events, so the workspace
    /// on screen is read again as if it had been announced.
    fn on_resync(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            files::update(app, files::Msg::GitChanged(workspace.clone()));
            file_tab::update(app, file_tab::Msg::Refresh(workspace));
        }
        terminal::on_resync(app);
    }

    fn can_run(app: &AppState, command: CommandId) -> bool {
        command == CommandId::SaveFile
            && app.nav.workspace().is_some_and(|workspace| {
                let tab = app.screens.workspace.file_tab.tab(workspace);
                tab.open.as_ref().is_some_and(file_tab::OpenFile::can_save)
            })
    }

    fn run_command(app: &mut AppState, command: CommandId, _tx: &mut Tx) {
        if command == CommandId::SaveFile
            && let Some(workspace) = app.nav.workspace().map(str::to_owned)
        {
            file_tab::update(app, file_tab::Msg::Save(workspace));
        }
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        terminal::on_tick(app, now, tx)
    }
}

/// Whether `workspace` is the one on screen. Panels only re-read for the
/// workspace a person is actually looking at.
fn is_showing(app: &AppState, workspace: &str) -> bool {
    app.nav.workspace() == Some(workspace)
}
