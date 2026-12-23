//! A workspace: its chats, diff, files and terminal, arranged by the
//! workbench. The panels themselves are other work packages'; see
//! `workbench::registry`.

mod view;
pub mod workbench;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// What the workspace screen remembers. One field per part of it.
#[derive(Default)]
pub struct State {
    pub workbench: workbench::State,
    /// STAND-IN(WP-07 panes and navigation): whether this pane shows its
    /// whole workbench or the chat column alone. WP-07 decides this per
    /// pane, from which one has focus; until then there is one pane, full.
    pub pane: workbench::Mode,
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Workspace { .. })
    }

    fn title(app: &AppState) -> String {
        app.nav.workspace().map(text::workspace_title).unwrap_or_default()
    }

    fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, cx, ui)
    }

    fn on_enter(app: &mut AppState) {
        workbench::update(app, workbench::Msg::Enter);
    }

    fn on_daemon_event(app: &mut AppState, _: &ArchcarEvent) {
        // The inventory may have just named the workspace on show, and with
        // it the repository whose default layout applies.
        if Self::handles(app.nav.current()) {
            workbench::update(app, workbench::Msg::Enter);
        }
    }

    fn on_resync(app: &mut AppState) {
        workbench::resync(app);
    }
}
