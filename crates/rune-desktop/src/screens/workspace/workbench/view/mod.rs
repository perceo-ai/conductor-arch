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

use rune::{Cx, El, Key, KeyEvent, Tx, col};

use super::model::Layout;
use super::model::drop::LeafRect;
use super::state::{self, Drag};
use super::update::{Msg, update};
use crate::domain::WorkspaceFacts;
use crate::state::AppState;

/// How much of the workbench a pane shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// Everything: the pane with focus.
    #[default]
    Full,
    /// The chat column alone, expanded, with no edit bar and no handles: a
    /// pane without focus, so two workbenches never fight for the width.
    Compact,
}

/// What every part of the tree needs to draw itself this frame.
pub(super) struct Frame<'a> {
    pub layout: &'a Layout,
    pub workspace: Option<&'a WorkspaceFacts>,
    pub editing: bool,
    /// In a compact workbench, the group holding chat: the only one drawn.
    pub only: Option<&'a str>,
    pub drag: Option<&'a Drag>,
    /// Where each group was on screen last frame, for resolving a drop.
    pub leaves: Vec<LeafRect>,
}

impl Frame<'_> {
    pub const fn compact(&self) -> bool {
        self.only.is_some()
    }
}

/// The workbench for the workspace on show.
pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut crate::ui::Ui, mode: Mode) -> El {
    let workbench = &app.screens.workspace.workbench;
    let layout = &state::active(app).layout;
    // A layout with no chat has no chat column to fall back to: all of it
    // shows.
    let only = match mode {
        Mode::Full => None,
        Mode::Compact => layout
            .leaf_of(super::model::PanelId::Chat)
            .map(|leaf| leaf.id.as_str()),
    };
    let editing = workbench.editing() && only.is_none();
    let mut frame = Frame {
        layout,
        workspace: state::workspace(app),
        editing,
        only,
        drag: workbench.drag.as_ref().filter(|_| editing),
        leaves: Vec::new(),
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
    body.child(tree.grow(1.0).min_h(0.0).key("workbench-tree"))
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
        .key("workbench")
}
