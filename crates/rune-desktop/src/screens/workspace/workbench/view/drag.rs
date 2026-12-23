//! Dragging a tab to move its panel: the tab is the source, the whole tree
//! is the target, and the model decides what a pointer position means.

use rune::{Align, Cx, El, PayloadHover, PointerEvent, Side, Tx, el};

use super::super::model::drop::{LeafRect, Rect};
use super::super::model::{Layout, PanelId, limits};
use super::super::registry;
use super::super::state::Drag;
use super::super::update::{Msg, update};
use super::{Frame, leaf, tabs};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::{radius, size};
use crate::ui::Ui;

/// What a dragged tab carries.
#[derive(Debug, Clone, Copy)]
pub struct PanelDrag(pub PanelId);

/// Make a tab draggable.
pub fn source(tab: El, panel: PanelId) -> El {
    tab.drag_payload(PanelDrag(panel))
        .drag_preview_label(registry::title(panel))
        .drag_threshold(limits::DRAG_THRESHOLD)
        .on_payload_drag_start(move |app: &mut AppState, _, _: &mut Tx| {
            update(app, Msg::DragStart(panel));
        })
        .on_payload_drag_end(|app: &mut AppState, _, _: &mut Tx| update(app, Msg::DragEnd))
}

/// Where each group and its tabs were drawn last frame.
pub fn measure(cx: &Cx<AppState>, layout: &Layout) -> Vec<LeafRect> {
    layout
        .leaves()
        .into_iter()
        .filter_map(|group| {
            let rect = Rect::from_layout(cx.layout(&leaf::key(group))?);
            // A collapsed group is all tab bar: a drop on it joins its tabs.
            let tab_bar = if group.collapsed {
                rect.h
            } else {
                cx.layout(&tabs::bar_key(group)).map_or(0.0, |bar| Rect::from_layout(bar).h)
            };
            let tabs = group
                .panels
                .iter()
                .filter_map(|panel| cx.layout(&tabs::tab_key(*panel)))
                .map(|tab| {
                    let tab = Rect::from_layout(tab);
                    (tab.x, tab.w)
                })
                .collect();
            Some(LeafRect { leaf: group.id.clone(), rect, tab_bar, tabs })
        })
        .collect()
}

/// Make the tree take dropped tabs.
pub fn target(tree: El, frame: &Frame) -> El {
    let (over, dropped) = (frame.leaves.clone(), frame.leaves.clone());
    tree.accepts_payload(|_: &AppState, payload| payload.is::<PanelDrag>())
        .on_payload_hover(move |app: &mut AppState, hover: &PayloadHover, _: &mut Tx| {
            match hover.point().filter(|_| hover.over()) {
                Some(point) => update(
                    app,
                    Msg::DragOver { x: point.window_x, y: point.window_y, leaves: over.clone() },
                ),
                None => update(app, Msg::DragAway),
            }
        })
        .on_payload_drop_as::<AppState, PanelDrag>(
            move |app: &mut AppState, drag: &PanelDrag, point: PointerEvent, _: &mut Tx| {
                update(
                    app,
                    Msg::Drop { panel: drag.0, x: point.window_x, y: point.window_y, leaves: dropped.clone() },
                );
            },
        )
}

/// A box drawn above everything at `rect`, which the pointer passes through.
fn mark(rect: Rect) -> El {
    el().w(rect.w)
        .h(rect.h)
        // Anchored under a zero-height line along the box's top edge.
        .anchored_rect([rect.x, rect.y, rect.w, 0.0], Side::Bottom, Align::Start, 0.0)
        .inert()
}

/// Show where the dragged panel would land.
pub fn preview(drag: &Drag, ui: &mut Ui) {
    let Some(target) = &drag.target else {
        return;
    };
    let accent = ui.theme.accent;
    ui.overlays.push(
        mark(target.preview)
            .fill(accent.wash.into())
            .border(size::FOCUS_RING, accent.fill.into())
            .radius(radius::MD)
            .role("status")
            .label(copy::DROP_HERE)
            .key("drop-preview"),
    );
    if let Some(caret) = target.caret {
        ui.overlays.push(mark(caret).fill(accent.fill.into()).key("drop-caret"));
    }
}
