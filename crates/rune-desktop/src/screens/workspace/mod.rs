//! A workspace: its chats, diff, files and terminal.
//!
//! Built so far: the chat timeline (`chat`). The tabs that pick a chat, the
//! composer, and the diff, files and terminal panes are later work
//! packages; see PARITY.md.

pub mod chat;
mod view;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// Everything the workspace screen keeps.
#[derive(Default)]
pub struct State {
    pub chat: chat::State,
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
            chat::update(app, chat::Msg::Open { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        chat::on_daemon_event(app, event);
    }

    fn on_resume(app: &mut AppState) {
        chat::on_resume(app);
    }

    fn on_poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
        chat::on_poll(app, clock, tx)
    }
}
