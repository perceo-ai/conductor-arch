//! Draws the workspace screen: a notice, one pane, or two.

use rune::{Cx, El, col, row};

use super::model::{self, Pane, Showing};
use super::{drop_zones, pane};
use crate::domain::{WorkspaceDrag, text};
use crate::settings::SplitDirection;
use crate::state::AppState;
use crate::strings::{connection, workspace as copy};
use crate::theme::size;
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
    match model::build(app) {
        Showing::Loading => ui::empty_state(ui, &icons::CIRCLE_DASHED, copy::LOADING, "")
            .key("workspace-loading"),
        Showing::Unreachable(reason) => ui::empty_state(
            ui,
            &icons::ALERT_CIRCLE,
            connection::UNREACHABLE_TITLE,
            reason,
        )
        .key("workspace-unreachable"),
        Showing::Archived(facts) => ui::empty_state(
            ui,
            &icons::HISTORY,
            &copy::archived_title(&text::workspace_title(&facts.name)),
            copy::ARCHIVED_DETAIL,
        )
        .key("workspace-archived"),
        Showing::Panes { panes, direction } => {
            let dragged = dragged_workspace(cx);
            let hover = app.screens.workspace.drop_hover;
            let frame = match direction {
                SplitDirection::Right => row(),
                SplitDirection::Down => col(),
            };
            panes
                .iter()
                .fold(frame, |frame, shown| {
                    let zones = dragged
                        .as_deref()
                        .filter(|name| *name != shown.facts.name)
                        .map(|_| drop_zones::view(ui, shown, hover));
                    let drawn = pane::view(app, cx, ui, shown, zones);
                    frame.child(sized(drawn, shown, direction))
                })
                .w_full()
                .h_full()
                .min_h(0.0)
                .key("workspace-panes")
        }
    }
}

/// Side by side, the pane with focus is the wider one: it carries the whole
/// workbench while the other shows a chat. Stacked panes share the height
/// evenly.
fn sized(drawn: El, pane: &Pane<'_>, direction: SplitDirection) -> El {
    let share = match direction {
        SplitDirection::Right if pane.split && pane.focused => size::PANE_FOCUS_SHARE,
        SplitDirection::Right | SplitDirection::Down => 1.0,
    };
    drawn.grow(share).min_w(0.0).min_h(0.0)
}

/// The workspace being dragged over the window, if one is.
fn dragged_workspace(cx: &Cx<AppState>) -> Option<String> {
    let drag = cx.active_app_drag()?;
    let workspace = drag.payload().downcast_ref::<WorkspaceDrag>()?;
    Some(workspace.name.clone())
}
