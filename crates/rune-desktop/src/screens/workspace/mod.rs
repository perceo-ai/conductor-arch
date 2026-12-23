//! The workspace screen: one or two panes, each showing one workspace.
//!
//! This folder owns the panes themselves: which workspaces are on screen,
//! which pane has focus, the bar across the top of each, and putting it all
//! back after a restart or a switch of machine. What goes *inside* a pane
//! (the workbench of chat, diff, files and terminal) belongs to other work
//! packages and is drawn through the seam in `workbench.rs`; the terminal
//! dock, in `terminal/`, is the first of them to be real.
//!
//! Other code opens workspaces through [`Msg`]: `Msg::OpenInSplit` for "open
//! beside what is showing", and plain `update::Msg::Navigate` for "open here".

pub mod changes;
mod chats;
pub mod diff_viewer;
mod drop_zones;
mod fetch;
mod model;
mod open_in;
mod pane;
pub mod panes;
mod review;
mod state;
pub mod terminal;
mod update;
mod view;
mod workbench;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

pub use fetch::Fetch;
use review::is_showing;
pub use state::{ChatSummary, Chats, DropZone, PaneMenu, Restore, State};
pub use update::{Msg, update};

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
        update::enter(app);
        review::enter(app);
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            terminal::update(app, terminal::Msg::Show { workspace });
        }
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        update::on_daemon_event(app, event);
        terminal::on_daemon_event(app, event);
        review::on_daemon_event(app, event);
    }

    fn on_inventory(app: &mut AppState) {
        update::on_inventory(app);
    }

    fn on_resync(app: &mut AppState) {
        chats::reload(app);
        terminal::on_resync(app);
        review::resync(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        terminal::on_tick(app, now, tx)
    }
}
