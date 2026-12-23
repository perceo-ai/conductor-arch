//! A workspace: its chats, diff, files and terminal, arranged by the
//! workbench. The workbench and the terminal dock are built; the other
//! panels are stand-ins until their work packages land (see
//! `workbench::registry`).

pub mod terminal;
mod view;
pub mod workbench;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::commands::CommandId;
use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// What the workspace screen keeps between visits. One field per part of
/// it.
#[derive(Default)]
pub struct State {
    pub terminal: terminal::State,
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
        app.nav
            .workspace()
            .map(text::workspace_title)
            .unwrap_or_default()
    }

    fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, cx, ui)
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            terminal::update(app, terminal::Msg::Show { workspace });
        }
        workbench::update(app, workbench::Msg::Enter);
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        terminal::on_daemon_event(app, event);
        // The inventory may have just named the workspace on show, and with
        // it the repository whose default layout applies.
        if Self::handles(app.nav.current()) {
            workbench::update(app, workbench::Msg::Enter);
        }
    }

    fn can_run(app: &AppState, command: CommandId) -> bool {
        workbench::commands::can_run(app, command)
    }

    fn run_command(app: &mut AppState, command: CommandId, _: &mut Tx) {
        workbench::commands::run(app, command);
    }

    fn on_resync(app: &mut AppState) {
        terminal::on_resync(app);
        workbench::resync(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        terminal::on_tick(app, now, tx)
    }
}
