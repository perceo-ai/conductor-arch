//! A workspace: its chats, diff, files and terminal.
//!
//! Built so far: the chat timeline (`chat`) and the terminal dock
//! (`terminal`). The tabs that pick a chat, the composer, and the diff and
//! files panes are later work packages; see PARITY.md.

pub mod chat;
pub mod terminal;
mod view;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx, col};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// Everything the workspace screen keeps.
#[derive(Default)]
pub struct State {
    pub chat: chat::State,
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
            chat::update(
                app,
                chat::Msg::Open {
                    workspace: workspace.clone(),
                },
            );
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        chat::on_daemon_event(app, event);
        terminal::on_daemon_event(app, event);
    }

    fn on_resync(app: &mut AppState) {
        chat::on_resync(app);
        terminal::on_resync(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        let chat = chat::on_poll(app, now, tx);
        let terminal = terminal::on_tick(app, now, tx);
        chat || terminal
    }
}
