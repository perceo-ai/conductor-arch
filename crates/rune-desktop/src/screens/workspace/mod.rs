//! The workspace screen: one or two panes, each showing one workspace.
//!
//! This folder owns the panes themselves: which workspaces are on screen,
//! which pane has focus, the bar across the top of each, and putting it all
//! back after a restart or a switch of machine. What goes *inside* a pane
//! (the workbench of chat, diff, files and terminal) belongs to other work
//! packages and is drawn through the seam in `workbench.rs`.
//!
//! Other code opens workspaces through [`Msg`]: `Msg::OpenInSplit` for "open
//! beside what is showing", and plain `update::Msg::Navigate` for "open here".

mod chats;
mod drop_zones;
mod model;
mod open_in;
mod pane;
pub mod panes;
mod state;
mod update;
mod view;
mod workbench;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El};

use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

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
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        update::on_daemon_event(app, event);
    }

    fn on_inventory(app: &mut AppState) {
        update::on_inventory(app);
    }

    fn on_resync(app: &mut AppState) {
        chats::reload(app);
    }
}
