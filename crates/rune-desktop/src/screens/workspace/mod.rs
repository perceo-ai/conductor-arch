//! A workspace: its chats, diff, files and terminal. Only the terminal dock
//! is built; the rest is a stand-in until its work packages land (see
//! PARITY.md).

pub mod terminal;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx, col};

use crate::domain::text;
use crate::screens::{Screen, placeholder};
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// What the workspace screen keeps between visits.
#[derive(Default)]
pub struct State {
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
            .child(placeholder::view(ui, &Self::title(app)));
        let page = col().w_full().h_full().child(rest);
        match app.nav.workspace() {
            Some(workspace) => page.child(terminal::view(app, ui, workspace)),
            None => page,
        }
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        terminal::on_daemon_event(app, event);
    }

    fn on_resync(app: &mut AppState) {
        terminal::on_resync(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        terminal::on_tick(app, now, tx)
    }
}
