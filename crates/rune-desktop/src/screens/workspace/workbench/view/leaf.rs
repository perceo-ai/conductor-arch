//! One group: its tab bar and the body of the panel showing.

use rune::{Cx, El, col};

use super::super::model::{Leaf, PanelId, limits};
use super::super::registry;
use super::super::update::{Msg, send};
use super::{Frame, tabs};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::{size, space};
use crate::ui::{self, Ui, icons};

pub fn key(leaf: &Leaf) -> String {
    format!("leaf-{}", leaf.id)
}

pub fn view(frame: &Frame, app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui, leaf: &Leaf, rail: bool) -> El {
    // A compact workbench shows its chat column expanded whatever is stored.
    let collapsed = leaf.collapsed && !frame.compact();
    if collapsed && rail {
        return self::rail(ui, leaf);
    }
    let group = col().w_full().h_full().min_w(0.0).min_h(0.0);
    let has_bar = leaf.shows_tabs() || collapsed || frame.editing;
    let group = if has_bar {
        group.child(tabs::view(frame, app, ui, leaf, collapsed))
    } else {
        group
    };
    let group = match leaf.active_panel() {
        Some(panel) if !collapsed => group.child(body(frame, app, cx, ui, panel, has_bar)),
        _ => group,
    };
    group.key(key(leaf))
}

/// The body of the panel showing. Only that one is drawn: a panel under
/// another tab costs nothing.
fn body(frame: &Frame, app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui, panel: PanelId, has_bar: bool) -> El {
    let title = registry::title(panel);
    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(registry::body(panel, app, cx, ui, frame.pane))
        .label(title);
    // Under a tab bar it is that tab's panel; alone it is a region of its
    // own.
    body.role(if has_bar { "tabpanel" } else { "region" })
        .key(format!("panel-{}", panel.id()))
}

/// A collapsed group standing beside its sibling: a narrow column with a
/// button to expand it and one per panel, which expands straight to that
/// panel.
fn rail(ui: &Ui, leaf: &Leaf) -> El {
    let expand = ui::icon_button(&icons::CHEVRON_LEFT, copy::EXPAND)
        .on_press(send(Msg::Collapse { leaf: leaf.id.clone(), collapsed: false }))
        .build(&ui.kit)
        .key(format!("collapse-{}", leaf.id));
    let panels = leaf.panels.iter().map(|panel| {
        let title = registry::title(*panel);
        rune_kit::IconButton::new(registry::glyph(*panel))
            .variant(rune_kit::IconButtonVariant::GhostMuted)
            .label(copy::show(title))
            .help(title)
            .on_press(send(Msg::Activate(*panel)))
            .build(&ui.kit)
            .key(format!("rail-{}", panel.id()))
    });
    col()
        .w(limits::COLLAPSED_RAIL)
        .items_center()
        .gap(space::XS)
        .py(space::SM)
        .child(expand)
        .children(panels.collect::<Vec<El>>())
        .role("group")
        .label(copy::PANELS)
        .min_h(size::ICON_BUTTON)
        .key(key(leaf))
}
