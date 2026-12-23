//! The panel registry: what each of the twelve panels is called, its icon,
//! its tab badge, and what draws its body.
//!
//! This is where a panel's own work package plugs in: replace that panel's
//! arm in [`body`] with a call to its view. Until then the arm draws a
//! placeholder that says which panel will be there.

use rune::{Cx, El, Icon, col, icon, row};

use super::model::{PanelId, PanelKind, limits};
use crate::domain::WorkspaceFacts;
use crate::screens::workspace::model::Pane;
use crate::screens::workspace::{chat_tabs, pull_request, review, terminal};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons, label};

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
#[must_use]
pub fn badge(panel: PanelId, workspace: &WorkspaceFacts) -> Option<String> {
    let count = |n: usize| (n > 0).then(|| n.to_string());
    match panel {
        PanelId::Summary => count(workspace.blocked_tasks).or_else(|| count(workspace.open_tasks)),
        PanelId::Changes => count(workspace.changed_files),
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

/// Draw a panel's body in `pane`. One arm per panel: a panel's package
/// replaces its placeholder arm with its own view.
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
        PanelId::Pr => col()
            .w_full()
            .children(pull_request::strip::view(app, ui, &pane.facts.name)),
        PanelId::Checks => pull_request::checks_panel::view(app, ui, &pane.facts.name),
        // WP-15: the changed files, by scope.
        PanelId::Changes => review::changes(app, ui, &pane.facts.name),
        // STAND-IN(WP-13 summary,
        // WP-14 files, WP-15 changes, WP-16 checks, and the packages for
        // todos, checkpoints, processes, timeline and context): each takes
        // its arm when it lands.
        PanelId::Summary
        | PanelId::Todos
        | PanelId::Checkpoints
        | PanelId::Processes
        | PanelId::Timeline
        | PanelId::Context => placeholder(panel, ui),
    }
}

/// What stands where a panel will be.
fn placeholder(panel: PanelId, ui: &Ui) -> El {
    let name = title(panel);
    match panel.kind() {
        // A strip is one row tall: no room for an empty state.
        PanelKind::Strip => row()
            .w_full()
            .h(limits::STRIP_HEIGHT)
            .items_center()
            .gap(space::MD)
            .px(space::LG)
            .child(icon(glyph(panel), size::ICON).color(ui.theme.text.faint.into()))
            .child(label(name, typography::SMALL_STRONG, ui.theme.text.label))
            .child(label(&copy::panel_pending(name), typography::SMALL, ui.theme.text.faint).truncate()),
        PanelKind::Tab | PanelKind::Dock => {
            ui::empty_state(ui, glyph(panel), name, &copy::panel_pending(name))
        }
    }
}
