//! The workspace screen: one or two panes, each showing one workspace.
//!
//! This folder owns the panes themselves: which workspaces are on screen,
//! which pane has focus, the bar across the top of each, and putting it all
//! back after a restart or a switch of machine. What goes *inside* a pane
//! (the workbench of chat, diff, files and terminal) belongs to other work
//! packages and is drawn by `workbench/`, which arranges the panels; the
//! terminal dock, in `terminal/`, is the first panel to be real.
//!
//! Other code opens workspaces through [`Msg`]: `Msg::OpenInSplit` for "open
//! beside what is showing", and plain `update::Msg::Navigate` for "open here".

pub mod alerts;
pub mod changes;
pub mod chat;
pub mod chat_tabs;
mod chats;
pub mod composer;
pub mod diff_viewer;
mod drop_zones;
mod fetch;
mod file_hooks;
pub mod file_tab;
pub mod files;
mod model;
mod open_in;
mod pane;
pub mod panels;
pub mod panes;
pub mod pull_request;
mod review;
pub mod search;
mod state;
pub mod terminal;
mod update;
mod view;
pub mod workbench;

// Named `tests.rs` so the quality checks read it as test code.
#[cfg(test)]
#[path = "file_host/tests.rs"]
mod file_tests;
#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::commands::CommandId;
use crate::domain::text;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::ui::Ui;

pub use fetch::Fetch;
pub use open_in::has_menu as has_open_menu;
use review::is_showing;
pub use chats::summary as chat_summary;
pub use state::{ChatSummary, Chats, DropZone, PaneMenu, Restore, State};
pub use update::{Msg, reopened_unasked, update};

/// The key of the pane showing this workspace: what "Focus workspace"
/// puts the keyboard in.
#[must_use]
pub fn pane_key(workspace: crate::domain::WorkspaceId) -> String {
    format!("pane-{}", workspace.0)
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
        update::enter(app);
        review::enter(app);
        if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
            diff_viewer::came_back(app, &workspace);
            panels::update(app, panels::Msg::Show(workspace.clone()));
            pull_request::update(app, pull_request::Msg::Show(workspace.clone()));
            terminal::update(app, terminal::Msg::Show { workspace });
        }
        workbench::update(app, workbench::Msg::Enter);
        file_hooks::on_enter(app);
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        update::on_daemon_event(app, event);
        chat::on_daemon_event(app, event);
        chat_tabs::on_daemon_event(app, event);
        composer::on_daemon_event(app, event);
        alerts::on_daemon_event(app, event);
        panels::on_daemon_event(app, event);
        pull_request::on_daemon_event(app, event);
        terminal::on_daemon_event(app, event);
        file_hooks::on_daemon_event(app, event);
        review::on_daemon_event(app, event);
    }

    fn on_inventory(app: &mut AppState) {
        update::on_inventory(app);
        chat_tabs::on_inventory(app);
        // The inventory may have just named the workspace on show, and with
        // it the repository whose default layout applies.
        if Self::handles(app.nav.current()) {
            workbench::update(app, workbench::Msg::Enter);
        }
        // Last: where a clicked notification leads wins over what the panes
        // were restored to.
        alerts::advance(app);
    }

    fn on_archductors(app: &mut AppState) {
        alerts::advance(app);
    }

    fn on_resync(app: &mut AppState) {
        chats::reload(app);
        chat::on_resync(app);
        chat_tabs::on_resync(app);
        composer::on_resync(app);
        panels::on_resync(app);
        pull_request::on_resync(app);
        alerts::on_resync(app);
        terminal::on_resync(app);
        workbench::resync(app);
        file_hooks::on_resync(app);
        review::resync(app);
    }

    fn can_run(app: &AppState, command: CommandId) -> bool {
        if workbench::commands::can_run(app, command)
            || file_hooks::can_run(app, command)
            || chat_tabs::can_run(app, command)
            || composer::can_run(app, command)
        {
            return true;
        }
        if chat::can_run(app, chats::focused(app), command) {
            return true;
        }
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
        workbench::commands::run(app, command, tx);
        file_hooks::run_command(app, command);
        chat_tabs::run_command(app, command);
        chat::run_command(app, chats::focused(app), command, tx);
        composer::run_command(app, command, tx);
        let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
            return;
        };
        match command {
            CommandId::OpenPullRequest => pull_request::open_in_browser(app, tx, &workspace),
            CommandId::StartReview => {
                pull_request::update(app, pull_request::Msg::Review(workspace));
            }
            // The workbench answered above. Asking it twice undid every
            // toggle it has.
            _ => {}
        }
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        // The Archductor page shows a chat too, through the same timeline.
        chat::showing(app, &chats::drawn(app), &chats::covered(app));
        composer::showing(app);
        let chat = chat::on_tick(app, now, tx);
        let chat = chat_tabs::on_tick(app, tx) || chat;
        let chat = composer::on_tick(app, now, tx) || chat;
        let alerts = alerts::on_tick(app);
        // Draws nothing itself: it only posts notifications.
        alerts::look_for_questions(app, now, tx);
        let pull_request = pull_request::on_tick(app, now, tx);
        let terminal = terminal::on_tick(app, now, tx);
        let panels = panels::sync(app);
        let files = files::sync(app);
        let file = file_tab::on_tick(app, tx);
        let file = diff_viewer::on_tick(app, tx) || file;
        let search = search::on_tick(app, now, tx);
        // Draws nothing itself: a retried read lands as a change of its own.
        workbench::on_tick(app, now, tx);
        chat || alerts || pull_request || terminal || panels || files || file || search
    }
}
