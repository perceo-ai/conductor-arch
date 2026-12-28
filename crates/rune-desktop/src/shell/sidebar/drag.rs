//! Dropping a workspace's row on another row, on a section's heading, or on
//! its repository's: the targets, and the line that shows where it would go.
//! What a drop does is [`super::arrange`].

use rune::{El, PayloadHover, PayloadHoverPhase, Tx, el};

use super::arrange::{Landing, Msg, accepts, update};
use crate::domain::{WorkspaceDrag, WorkspaceId};
use crate::state::AppState;
use crate::theme::{radius, size};
use crate::ui::Ui;

/// Make `target` a place to drop a workspace. `landing` says where it lands
/// for a pointer at `y` of the target's height `h`.
fn drop_target(target: El, landing: impl Fn(f32, f32) -> Landing + Clone + 'static) -> El {
    let (over, dropped) = (landing.clone(), landing.clone());
    target
        .accepts_payload(move |app: &AppState, payload| {
            payload
                .downcast_ref::<WorkspaceDrag>()
                .is_some_and(|drag| accepts(app, &drag.name, &landing(0.0, 1.0)))
        })
        .on_payload_hover(
            move |app: &mut AppState, hover: &PayloadHover, _: &mut Tx| {
                let here = |landing: &Landing| same_target(landing, &over(0.0, 1.0));
                match (hover.phase(), hover.point()) {
                    (PayloadHoverPhase::Leave, _) | (_, None) => {
                        // Leaving one target is reported after entering the
                        // next, and must not clear it.
                        if app.shell.sidebar_state.landing.as_ref().is_some_and(here) {
                            update(app, Msg::Hover(None));
                        }
                    }
                    (_, Some(point)) => update(app, Msg::Hover(Some(over(point.y, point.h)))),
                }
            },
        )
        .on_payload_drop(move |app: &mut AppState, payload, point, _: &mut Tx| {
            if let Some(drag) = payload.downcast_ref::<WorkspaceDrag>() {
                update(app, Msg::Drop(drag.name.clone(), dropped(point.y, point.h)));
            }
        })
}

fn same_target(one: &Landing, other: &Landing) -> bool {
    match (one, other) {
        (Landing::Beside { row, .. }, Landing::Beside { row: other, .. }) => row == other,
        _ => one == other,
    }
}

/// A row that takes drops, with a line where the dragged one would go.
pub fn row(app: &AppState, ui: &Ui, built: El, id: WorkspaceId) -> El {
    let landing = move |y: f32, h: f32| Landing::Beside {
        row: id,
        below: y >= h / 2.0,
    };
    let built = drop_target(built, landing);
    match app.shell.sidebar_state.landing {
        Some(Landing::Beside { row, below }) if row == id => {
            // Left, top, right, bottom.
            let (top, bottom) = if below {
                (None, Some(0.0))
            } else {
                (Some(0.0), None)
            };
            let line = el()
                .pin(Some(0.0), top, Some(0.0), bottom)
                .h(size::FOCUS_RING)
                .radius(radius::PILL)
                .fill(ui.theme.accent.fill.into())
                .inert()
                .a11y_hidden()
                .key("drop-line");
            built.child(line)
        }
        _ => built,
    }
}

/// A group's heading that takes drops, washed while one is over it.
pub fn heading(app: &AppState, ui: &Ui, built: El, landing: Landing) -> El {
    let over = app.shell.sidebar_state.landing.as_ref() == Some(&landing);
    let built = drop_target(built, move |_, _| landing.clone());
    if over {
        built.fill(ui.theme.accent.wash.into())
    } else {
        built
    }
}
