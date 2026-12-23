//! Drawing the workbench: the edit bar, the tree of splits and groups, and
//! the drop preview while a panel is dragged.

mod drag;
mod edit_bar;
mod leaf;
pub mod menu;
mod moves;
mod tabs;
#[cfg(test)]
mod tests;
mod tree;

use rune::{Cx, El, Key, KeyEvent, Tx, col, row};

use super::model::{Layout, PanelId};
use super::model::drop::LeafRect;
use super::state::{self, Drag};
use super::update::{Msg, send, update};
use crate::screens::workspace::model::Pane;
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons, label};

/// How much of the workbench a pane draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// Every panel of the layout: the pane with focus.
    Full,
    /// The chat column alone, expanded, with no edit bar and no handles:
    /// the pane beside it, so two workbenches never fight for the width.
    ChatOnly,
}

impl Extent {
    #[must_use]
    pub const fn of(pane: &Pane<'_>) -> Self {
        if pane.focused {
            Self::Full
        } else {
            Self::ChatOnly
        }
    }
}

/// What every part of the tree needs to draw itself this frame.
pub(super) struct Frame<'a> {
    pub layout: &'a Layout,
    pub pane: &'a Pane<'a>,
    pub editing: bool,
    /// In a compact workbench, the group holding chat: the only one drawn.
    pub only: Option<&'a str>,
    pub drag: Option<&'a Drag>,
    /// Where each group was on screen last frame, for resolving a drop.
    pub leaves: Vec<LeafRect>,
    /// How many files the Changes panel lists, while it is the one showing
    /// in its group: its tab counts what the list shows.
    pub listed_changes: Option<usize>,
}

impl Frame<'_> {
    pub const fn compact(&self) -> bool {
        self.only.is_some()
    }
}

/// The layout controls for the top bar of the pane with focus: what the
/// last layout command did, the layout menu, and the side panel's toggle.
#[must_use]
pub fn layout_menu(app: &AppState, ui: &mut Ui, pane: &Pane<'_>) -> Option<El> {
    let theme = ui.theme;
    let layout = &state::active_for(app, Some(pane.facts)).layout;
    let status = app.screens.workspace.workbench.status.as_deref().unwrap_or_default();
    // A live region, so a screen reader says it without moving focus.
    let status = label(status, typography::SMALL, theme.text.faint)
        .truncate()
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .key("layout-status");
    let controls = row()
        .items_center()
        .gap(space::MD)
        .shrink()
        .min_w(0.0)
        .child(status)
        .child(menu::button(app, ui));
    let controls = match layout.side_leaf() {
        Some(side) => {
            let name = if side.collapsed { copy::EXPAND_SIDE } else { copy::COLLAPSE_SIDE };
            controls.child(
                ui::icon_toggle(ui, &icons::PANEL_RIGHT, name, !side.collapsed, send(Msg::ToggleSide))
                    .key("toggle-side"),
            )
        }
        None => controls,
    };
    Some(controls.key("layout-controls"))
}

/// The workbench of one pane.
pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui, pane: &Pane<'_>) -> El {
    let workbench = &app.screens.workspace.workbench;
    let layout = &state::active_for(app, Some(pane.facts)).layout;
    let id = pane.facts.id.0;
    // A layout with no chat has no chat column to fall back to: all of it
    // shows.
    let only = match Extent::of(pane) {
        Extent::Full => None,
        Extent::ChatOnly => layout
            .leaf_of(super::model::PanelId::Chat)
            .map(|leaf| leaf.id.as_str()),
    };
    let editing = workbench.editing() && only.is_none();
    let mut frame = Frame {
        layout,
        pane,
        editing,
        only,
        drag: workbench.drag.as_ref().filter(|_| editing),
        leaves: Vec::new(),
        listed_changes: layout
            .leaf_of(PanelId::Changes)
            .filter(|leaf| !leaf.collapsed && leaf.active_panel() == Some(PanelId::Changes))
            .and_then(|_| app.screens.workspace.changes.listed_count(&pane.facts.name)),
    };
    if editing {
        frame.leaves = drag::measure(cx, layout);
    }
    let tree = tree::view(&frame, app, cx, ui);
    let tree = if editing { drag::target(tree, &frame) } else { tree };
    if let Some(drag) = frame.drag {
        drag::preview(drag, ui);
    }
    let body = col().w_full().h_full().min_h(0.0);
    let body = if editing {
        body.child(edit_bar::view(app, ui, layout))
    } else {
        body
    };
    let body = body
        .child(tree.grow(1.0).min_h(0.0).key("workbench-tree"))
        .on_key(|app: &mut AppState, event: &KeyEvent, _: &mut Tx| {
            // Escape leaves edit mode. A drag in progress takes Escape
            // itself, to cancel only the drag.
            let workbench = &app.screens.workspace.workbench;
            if event.key != Key::Escape || !workbench.editing() || workbench.drag.is_some() {
                return false;
            }
            update(app, Msg::Edit(false));
            true
        })
        .key("workbench");
    // Only the pane with focus has panels beside its chat.
    let body = match Extent::of(pane) {
        // Each wrapper passes the pane's height on: without `grow` a column is
        // as tall as what is in it, and a short chat would end mid-window.
        Extent::Full => col()
            .min_w(0.0)
            .min_h(0.0)
            .child(body.grow(1.0))
            .key(format!("pane-panels-{id}")),
        Extent::ChatOnly => body,
    };
    col()
        .min_w(0.0)
        .min_h(0.0)
        .child(body.grow(1.0))
        .key(format!("pane-workbench-{id}"))
}
