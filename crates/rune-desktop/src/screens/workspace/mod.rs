//! A workspace: its chats, diff, files and terminal. The pull request strip,
//! the Checks panel and the terminal dock are built; the rest is a stand-in until its work packages land (see
//! PARITY.md).

pub mod pull_request;
pub mod terminal;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx, col, row};

use crate::commands::CommandId;
use crate::domain::text;
use crate::screens::{Screen, placeholder};
use crate::state::{AppState, Route};
use crate::theme::size;
use crate::ui::Ui;

/// What the workspace screen keeps between visits.
#[derive(Default)]
pub struct State {
    pub pull_request: pull_request::State,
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
        let Some(workspace) = app.nav.workspace() else {
            return placeholder::view(ui, &Self::title(app));
        };
        let rest = col()
            .grow(1.0)
            .shrink()
            .h_full()
            .child(placeholder::view(ui, &Self::title(app)));
        // replace with WP-08 workbench: the Checks panel is one of its tabs.
        let checks = col()
            .w(size::DOCK)
            .h_full()
            .child(pull_request::checks_panel::view(app, ui, workspace));
        let middle = row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(rest)
            .child(checks);
        col()
            .w_full()
            .h_full()
            .children(pull_request::strip::view(app, ui, workspace))
            .child(middle)
            .child(terminal::view(app, ui, workspace))
    }

    fn on_enter(app: &mut AppState) {
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            pull_request::update(app, pull_request::Msg::Show(workspace.clone()));
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        pull_request::on_daemon_event(app, event);
        terminal::on_daemon_event(app, event);
    }

    fn on_resync(app: &mut AppState) {
        pull_request::on_resync(app);
        terminal::on_resync(app);
    }

    fn can_run(app: &AppState, command: CommandId) -> bool {
        let Some(workspace) = app.nav.workspace() else {
            return false;
        };
        match command {
            CommandId::OpenPullRequest => {
                pull_request::model::pull_request_url(app, workspace).is_some()
            }
            CommandId::StartReview => app.inventory.workspace(workspace).is_some(),
            _ => false,
        }
    }

    fn run_command(app: &mut AppState, command: CommandId, tx: &mut Tx) {
        let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
            return;
        };
        match command {
            CommandId::OpenPullRequest => pull_request::open_in_browser(app, tx, &workspace),
            CommandId::StartReview => {
                pull_request::update(app, pull_request::Msg::Review(workspace));
            }
            _ => {}
        }
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        let pull_request = pull_request::on_tick(app, now, tx);
        let terminal = terminal::on_tick(app, now, tx);
        pull_request || terminal
    }
}
