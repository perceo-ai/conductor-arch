//! The panel registry: what each of the twelve panels is called, its icon,
//! its tab badge, and what draws its body.
//!
//! This is where a panel's own work package plugs in: its arm in [`body`]
//! calls its view.

use rune::{Cx, El, Icon, col};

use super::model::PanelId;
use crate::domain::WorkspaceFacts;
use crate::screens::workspace::model::Pane;
use crate::screens::workspace::{chat_tabs, panels, pull_request, review, terminal};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::ui::{Ui, icons};

#[must_use]
pub const fn title(panel: PanelId) -> &'static str {
    match panel {
        PanelId::Chat => copy::CHAT,
        PanelId::Pr => copy::PULL_REQUEST,
        PanelId::Summary => copy::SUMMARY,
        PanelId::Files => copy::FILES,
        PanelId::Changes => copy::CHANGES,
        PanelId::Checks => copy::CHECKS,
        PanelId::Terminal => copy::TERMINAL,
        PanelId::Todos => copy::TODOS,
        PanelId::Checkpoints => copy::CHECKPOINTS,
        PanelId::Processes => copy::PROCESSES,
        PanelId::Timeline => copy::TIMELINE,
        PanelId::Context => copy::CONTEXT,
    }
}

#[must_use]
pub const fn glyph(panel: PanelId) -> &'static Icon {
    match panel {
        PanelId::Chat => &icons::SEND,
        PanelId::Pr => &icons::GIT_PULL_REQUEST,
        PanelId::Summary => &icons::FILE_TEXT,
        PanelId::Files => &icons::FOLDER,
        PanelId::Changes => &icons::GIT_COMPARE,
        PanelId::Checks | PanelId::Todos => &icons::CIRCLE_CHECK,
        PanelId::Terminal => &icons::TERMINAL,
        PanelId::Checkpoints | PanelId::Timeline => &icons::HISTORY,
        PanelId::Processes => &icons::MONITOR,
        PanelId::Context => &icons::PAPERCLIP,
    }
}

/// The count beside a panel's tab title, when there is something to count.
/// `listed_changes` is how many files the Changes panel is listing, while
/// it shows: its tab follows the scope it is on, so the tab and the list
/// agree. Otherwise the tab counts every change the daemon knows of.
#[must_use]
pub fn badge(panel: PanelId, workspace: &WorkspaceFacts, listed_changes: Option<usize>) -> Option<String> {
    let count = |n: usize| (n > 0).then(|| n.to_string());
    match panel {
        PanelId::Summary => count(workspace.blocked_tasks).or_else(|| count(workspace.open_tasks)),
        PanelId::Changes => count(listed_changes.unwrap_or(workspace.changed_files)),
        PanelId::Checks => {
            let activity = workspace.activity?;
            if activity.run_script {
                Some(copy::RUNNING.to_owned())
            } else {
                count(activity.agent_sessions)
            }
        }
        _ => None,
    }
}

/// Draw a panel's body in `pane`. One arm per panel.
pub fn body(panel: PanelId, app: &AppState, _cx: &mut Cx<AppState>, ui: &mut Ui, pane: &Pane<'_>) -> El {
    match panel {
        // The dock brings its own height for standing alone under a page;
        // here its group decides how tall it is. Its state is that of the
        // pane with focus, the only one that draws it.
        PanelId::Terminal => terminal::view(app, ui, &pane.facts.name).h_full(),
        // WP-12: the chat tabs, and under them the diff, the open file or
        // the chat, whichever is on show.
        PanelId::Chat => chat_tabs::view(app, ui, pane),
        // WP-16: the Files panel.
        PanelId::Files => super::super::files::view(app, ui, &pane.facts.name),
        // WP-17: the pull request strip, absent while there is nothing to
        // say, and the checks.
        // The strip takes the whole of its band, so no gap is left between
        // it and the group below.
        PanelId::Pr => col()
            .w_full()
            .h_full()
            .children(pull_request::strip::view(app, ui, &pane.facts.name)),
        PanelId::Checks => pull_request::checks_panel::view(app, ui, &pane.facts.name),
        // WP-15: the changed files, by scope.
        PanelId::Changes => review::changes(app, ui, &pane.facts.name),
        // WP-19: the six smaller panels.
        PanelId::Summary => panels::summary::view(app, ui, &pane.facts.name),
        PanelId::Todos => panels::todos::view(app, ui, &pane.facts.name),
        PanelId::Checkpoints => panels::checkpoints::view(app, ui, &pane.facts.name),
        PanelId::Processes => panels::processes::view(app, ui, &pane.facts.name),
        PanelId::Timeline => panels::timeline::view(app, ui, &pane.facts.name),
        PanelId::Context => panels::context::view(app, ui, &pane.facts.name),
    }
}
