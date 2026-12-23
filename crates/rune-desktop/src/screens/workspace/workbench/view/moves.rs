//! Moving a panel without a pointer: the same destinations a drag offers,
//! as menu items. Each tab has them on its context menu while editing, and
//! each group has a button for the panel it is showing.

use rune::El;

use super::super::model::{Edge, Layout, Leaf, Move, PanelId};
use super::super::registry;
use super::super::state;
use super::super::update::{Msg, send};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{self, Ui, icons};

const STEPS: [(&str, &str, Move); 8] = [
    ("earlier", copy::MOVE_EARLIER, Move::Earlier),
    ("later", copy::MOVE_LATER, Move::Later),
    ("previous-group", copy::MOVE_PREVIOUS_GROUP, Move::PreviousGroup),
    ("next-group", copy::MOVE_NEXT_GROUP, Move::NextGroup),
    ("split-left", copy::SPLIT_LEFT, Move::Split(Edge::Left)),
    ("split-right", copy::SPLIT_RIGHT, Move::Split(Edge::Right)),
    ("split-up", copy::SPLIT_UP, Move::Split(Edge::Top)),
    ("split-down", copy::SPLIT_DOWN, Move::Split(Edge::Bottom)),
];

fn list(layout: &Layout, panel: PanelId, editing: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    if editing {
        for (index, (key, name, step)) in STEPS.into_iter().enumerate() {
            // Within the group, to another group, to a new group.
            if index == 2 || index == 4 {
                entries.push(Entry::Separator);
            }
            let possible = layout.keyboard_drop(panel, step).is_some();
            entries.push(
                Item::new(key, name, send(Msg::Move { panel, step }))
                    .disabled(!possible)
                    .into(),
            );
        }
        entries.push(Entry::Separator);
    }
    // The last panel on screen cannot be hidden, so it is not offered.
    if layout.can_hide(panel) {
        let hide = copy::hide(registry::title(panel));
        entries.push(Item::new("hide", &hide, send(Msg::Hide(panel))).icon(&icons::X).into());
    } else if entries.last().is_some_and(|entry| matches!(entry, Entry::Separator)) {
        entries.pop();
    }
    entries
}

/// A tab's context menu, for the layout as it is when the menu opens.
pub fn entries(app: &AppState, panel: PanelId, editing: bool) -> Vec<Entry> {
    let editing = editing && app.screens.workspace.workbench.editing();
    list(&state::active(app).layout, panel, editing)
}

/// The group's button for moving the panel it is showing.
pub fn button(app: &AppState, ui: &mut Ui, layout: &Layout, leaf: &Leaf, panel: PanelId) -> El {
    let name = copy::move_panel(registry::title(panel));
    let trigger = ui::icon_button(&icons::ELLIPSIS, &name).build(&ui.kit);
    Menu::new(&format!("move-{}", leaf.id), &name)
        .entries(list(layout, panel, true))
        .build(app, ui, trigger)
}
