//! Lays out the workspace's panels.
//!
//! A stand-in: the diff viewer with the Changes panel beside it.
//! replace with WP-08 workbench (split tree, tabs, presets); the panels
//! themselves do not change when it lands.

use rune::{El, row};
use rune_kit::Divider;

use super::{changes, diff_viewer};
use crate::state::AppState;
use crate::theme::size;
use crate::ui::Ui;

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let Some(workspace) = app.nav.workspace() else {
        return row();
    };
    let viewer = diff_viewer::view(app, ui, workspace)
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let panel = changes::view(app, ui, workspace).w(size::CHANGES_PANEL);
    row()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(viewer)
        .child(Divider::vertical().build(&ui.kit))
        .child(panel)
        .key("workspace-panels")
}
