//! The panel registry: what each of the twelve panels is called, its icon,
//! its tab badge, and what draws its body.
//!
//! This is where a panel's own work package plugs in: replace that panel's
//! arm in [`body`] with a call to its view. Until then the arm draws a
//! placeholder that says which panel will be there.

use rune::{Cx, El, Icon, col, icon, row};

use super::model::{PanelId, PanelKind, limits};
use crate::domain::WorkspaceFacts;
use crate::screens::workspace::model::{ChatLine, Pane};
use crate::screens::workspace::{chat as timeline, composer, pull_request, review, terminal};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::strings::workspace as pane_copy;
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
        // WP-16: an open file takes the chat's place, as a file tab does.
        PanelId::Chat if super::super::file_tab::is_open(app, &pane.facts.name) => {
            super::super::file_tab::view(app, ui, &pane.facts.name).h_full()
        }
        // WP-15: an open diff takes the chat's place until it is closed.
        // WP-09: otherwise the timeline of the chat the pane's workspace was
        // left on.
        PanelId::Chat => review::center(app, ui, &pane.facts.name).unwrap_or_else(|| chat(app, ui, pane)),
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

/// The chat the pane's workspace was left on (WP-09 draws the timeline),
/// or why there is none.
fn chat(app: &AppState, ui: &mut Ui, pane: &Pane<'_>) -> El {
    let theme = ui.theme;
    let id = pane.facts.id.0;
    let (title, detail) = match pane.chat {
        ChatLine::Showing(chat) => {
            // `stand-in`: replace with WP-12 chat tabs. Until then one line
            // says which chat the timeline under it is.
            let title = label(&chat.title, typography::SMALL_STRONG, theme.text.label)
                .truncate()
                .px(space::PAGE)
                .py(space::SM)
                .key(format!("pane-chat-{id}"));
            let rows = timeline::view(app, ui, chat.id.0).grow(1.0).min_h(0.0);
            // WP-11: what the person says next, under what has been said.
            let composer = composer::view(app, ui, chat.id.0);
            return col()
                .w_full()
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .clip_rounded(0.0)
                .child(title)
                .child(rows)
                .child(composer);
        }
        ChatLine::Loading => (pane_copy::CHATS_LOADING, ""),
        ChatLine::Failed(reason) => (pane_copy::CHATS_FAILED, reason),
        ChatLine::None => (pane_copy::NO_CHATS, pane_copy::NO_CHATS_DETAIL),
    };
    col()
        .w_full()
        .h_full()
        .center()
        .gap(space::MD)
        .padding(space::XXL)
        .clip_rounded(0.0)
        .child(icon(&icons::CIRCLE_DASHED, size::ICON_LARGE).color(theme.text.faint.into()))
        .child(label(title, typography::HEADING, theme.text.heading).key(format!("pane-chat-{id}")))
        .child(label(detail, typography::SMALL, theme.text.label).wrap())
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
