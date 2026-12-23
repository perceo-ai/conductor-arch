//! Where a dragged workspace can land on a pane. Drawn over the pane only
//! while a workspace is being dragged, and never over the pane it came from.
//!
//! A pane in a split has one target: show the workspace here. A lone pane
//! also offers its right and bottom edges, which open the workspace beside
//! what is showing. The targets tile the pane, so none hides another.

use rune::{El, PayloadHover, PayloadHoverPhase, Tx, el};

use super::model::Pane;
use super::state::DropZone;
use super::update::{Msg, update};
use crate::domain::WorkspaceDrag;
use crate::state::AppState;
use crate::strings::workspace as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui};

pub fn view(ui: &Ui, pane: &Pane<'_>, hover: Option<DropZone>) -> El {
    let here = DropZone::Here(pane.index);
    let layer = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    if pane.split {
        return layer
            .child(zone(ui, here, hover).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
            .key(format!("drop-zones-{}", pane.index));
    }
    let rest = 1.0 - size::DROP_EDGE;
    layer
        .child(
            zone(ui, here, hover)
                .pin(Some(0.0), Some(0.0), None, None)
                .w_frac(rest)
                .h_frac(rest),
        )
        .child(
            zone(ui, DropZone::SplitRight, hover)
                .pin(None, Some(0.0), Some(0.0), None)
                .w_frac(size::DROP_EDGE)
                .h_frac(rest),
        )
        .child(
            zone(ui, DropZone::SplitDown, hover)
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h_frac(size::DROP_EDGE),
        )
        .key(format!("drop-zones-{}", pane.index))
}

fn zone(ui: &Ui, zone: DropZone, hover: Option<DropZone>) -> El {
    let theme = &ui.theme;
    let over = hover == Some(zone);
    let (label, key) = match zone {
        DropZone::Here(index) => (copy::DROP_HERE, format!("drop-here-{index}")),
        DropZone::SplitRight => (copy::DROP_SPLIT_RIGHT, "drop-split-right".to_owned()),
        DropZone::SplitDown => (copy::DROP_SPLIT_DOWN, "drop-split-down".to_owned()),
    };
    let (fill, text) = if over {
        (theme.accent.wash, theme.accent.on_wash)
    } else {
        (theme.overlay.scrim, theme.text.heading)
    };
    // On a plate of its own, so it reads over whatever the pane shows.
    let name = el()
        .px(space::MD)
        .py(space::XS)
        .radius(radius::MD)
        .fill(theme.surface.panel.into())
        .child(ui::label(label, typography::SMALL_STRONG, text));
    let face = el()
        .w_full()
        .h_full()
        .center()
        .radius(radius::MD)
        .fill(fill.into())
        .border(size::BORDER, theme.accent.edge.into())
        .child(name);
    el().padding(space::XS)
        .child(face)
        .label(label)
        .accepts_payload(|_: &AppState, payload| payload.is::<WorkspaceDrag>())
        .on_payload_hover(move |app: &mut AppState, hover: &PayloadHover, _: &mut Tx| {
            let now = match hover.phase() {
                PayloadHoverPhase::Enter | PayloadHoverPhase::Over => Some(zone),
                PayloadHoverPhase::Leave => None,
            };
            // Leaving one zone is reported after entering the next, and
            // must not clear it.
            let current = app.screens.workspace.drop_hover;
            if now.is_some() || current == Some(zone) {
                update(app, Msg::DropHover(now));
            }
        })
        .on_payload_drop(move |app: &mut AppState, payload, _, _: &mut Tx| {
            if let Some(workspace) = payload.downcast_ref::<WorkspaceDrag>() {
                let name = workspace.name.clone();
                update(app, Msg::Drop { name, zone });
            }
        })
        .key(key)
}
