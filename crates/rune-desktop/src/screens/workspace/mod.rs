//! A workspace: its chats, diff, files and terminal.
//!
//! Built so far (PARITY.md): the Changes panel and the diff viewer it opens
//! (WP-15), and the terminal dock (WP-18). The other panels, and the
//! workbench that arranges them, are their own work packages; until the
//! workbench lands, [`view`] lays the panels out itself.

pub mod changes;
pub mod diff_viewer;
mod fetch;
pub mod terminal;
#[cfg(test)]
mod tests;
mod view;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx, col};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

pub use fetch::Fetch;

/// Every panel's state, each keyed by workspace name inside.
#[derive(Default)]
pub struct State {
    pub changes: changes::State,
    pub diff_viewer: diff_viewer::State,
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
        // replace with WP-10 workspace layout
        let rest = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(view::view(app, ui));
        let page = col().w_full().h_full().child(rest);
        match app.nav.workspace() {
            Some(workspace) => page.child(terminal::view(app, ui, workspace)),
            None => page,
        }
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            changes::update(app, changes::Msg::Show(workspace.clone()));
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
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
        terminal::on_daemon_event(app, event);
    }

    /// Git activity may have been among the missed events, so the workspace
    /// on screen is read again as if it had been announced.
    fn on_resync(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            changes::update(app, changes::Msg::GitChanged(workspace.clone()));
            diff_viewer::update(app, diff_viewer::Msg::GitChanged(workspace));
        }
        terminal::on_resync(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        terminal::on_tick(app, now, tx)
    }
}

/// Whether `workspace` is the one on screen. Reading a workspace's changes
/// tells the daemon it has been looked at, so panels only re-read for the
/// workspace a person is actually looking at.
fn is_showing(app: &AppState, workspace: &str) -> bool {
    app.nav.workspace() == Some(workspace)
}
