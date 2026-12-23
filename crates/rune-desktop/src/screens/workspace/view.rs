//! The workspace screen: a bar with the layout controls, over the workbench.
//!
//! STAND-IN(WP-07 panes and navigation): WP-07 owns the pane top bar (chat
//! tabs, the pane controls) and decides which pane has focus. Until it
//! lands this draws one pane with a bar of its own; WP-07 replaces
//! [`bar`] with its top bar, places `workbench::menu_button` in it, and
//! passes `Mode::Compact` for a pane without focus.

use rune::{Cx, El, col, el, row};

use super::workbench::{self, Msg};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons, label};

pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
    let bar = bar(app, ui);
    col()
        .w_full()
        .h_full()
        .child(bar)
        .child(workbench::view(app, cx, ui, app.screens.workspace.pane).grow(1.0).min_h(0.0))
        .key("workspace")
}

fn bar(app: &AppState, ui: &mut Ui) -> El {
    let theme = ui.theme;
    let layout = &workbench::active(app).layout;
    let status = app.screens.workspace.workbench.status.as_deref().unwrap_or_default();
    let bar = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .px(space::MD)
        .py(space::XS)
        .child(workbench::menu_button(app, ui))
        .child(el().grow(1.0))
        // What the last layout command did. A live region, so a screen
        // reader says it without moving focus.
        .child(
            label(status, typography::SMALL, theme.text.faint)
                .truncate()
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .key("layout-status"),
        );
    let bar = match layout.side_leaf() {
        Some(side) => {
            let name = if side.collapsed { copy::EXPAND_SIDE } else { copy::COLLAPSE_SIDE };
            bar.child(
                ui::icon_toggle(ui, &icons::PANEL_RIGHT, name, !side.collapsed, workbench::send(Msg::ToggleSide))
                    .key("toggle-side"),
            )
        }
        None => bar,
    };
    bar.border_sides([0.0, 0.0, size::BORDER, 0.0], theme.border.hairline.into())
        .key("workspace-bar")
}
