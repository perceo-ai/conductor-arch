//! A workspace: its chats, diff, files and terminal.
//!
//! Built so far: the terminal dock (`terminal`), and the Summary, Todos,
//! Checkpoints, Processes, Timeline and Context panels (`panels`, PARITY.md
//! WP-19). The other panels, and the workbench that arranges them all, are
//! their own work packages.

pub mod panels;
pub mod terminal;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx, col};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// What the workspace screen keeps between visits.
#[derive(Default)]
pub struct State {
    /// Every panel's state, each keyed by workspace name inside.
    pub panels: panels::State,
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
        let Some(workspace) = app.nav.workspace() else {
            return col();
        };
        // replace with WP-08 workbench
        let rest = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(panels::view(app, ui, workspace));
        col()
            .w_full()
            .h_full()
            .child(rest)
            .child(terminal::view(app, ui, workspace))
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            panels::update(app, panels::Msg::Show(workspace.clone()));
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        panels::on_daemon_event(app, event);
        terminal::on_daemon_event(app, event);
    }

    fn on_resync(app: &mut AppState) {
        panels::on_resync(app);
        terminal::on_resync(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        terminal::on_tick(app, now, tx)
    }
}
