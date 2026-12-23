//! Lays out the workspace's panels.
//!
//! A stand-in: the file tab with the Files panel beside it, over the
//! terminal dock. replace with WP-08 workbench (split tree, tabs, presets);
//! the panels themselves do not change when it lands.

use rune::{El, col, row};
use rune_kit::Divider;

use super::{file_tab, files, terminal};
use crate::state::AppState;
use crate::theme::size;
use crate::ui::Ui;

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let Some(workspace) = app.nav.workspace() else {
        return row();
    };
    let tab = file_tab::view(app, ui, workspace)
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let panel = files::view(app, ui, workspace).w(size::FILES_PANEL);
    let panels = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(tab)
        .child(Divider::vertical().build(&ui.kit))
        .child(panel)
        .key("workspace-panels");
    col()
        .w_full()
        .h_full()
        .child(panels)
        .child(terminal::view(app, ui, workspace))
}
