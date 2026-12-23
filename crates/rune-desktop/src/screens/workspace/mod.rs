//! A workspace: its chats, diff, files and terminal.
//!
//! Built so far (PARITY.md WP-19): the Summary, Todos, Checkpoints,
//! Processes, Timeline and Context panels, in `panels`. The other panels,
//! and the workbench that arranges them all, are their own work packages.

pub mod panels;
#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, row};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// Every panel's state, each keyed by workspace name inside.
#[derive(Default)]
pub struct State {
    pub panels: panels::State,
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
        match app.nav.workspace() {
            Some(workspace) => panels::view(app, ui, workspace),
            None => row(),
        }
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            panels::update(app, panels::Msg::Show(workspace));
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        panels::on_daemon_event(app, event);
    }

    fn on_resync(app: &mut AppState) {
        panels::on_resync(app);
    }
}
