//! The tree of splits. A split between two open subtrees is a resizable
//! pane pair; a collapsed subtree or a strip takes a fixed size and its
//! sibling the rest.

use rune::{Cx, El, col, el, row};
use rune_kit::shell::{SplitAxis, SplitPane};

use super::super::model::sizing::{self, Share};
use super::super::model::{Direction, Node, PanelId, Split, limits};
use super::super::seams;
use super::super::update::{Msg, update};
use super::{Frame, leaf};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::size;
use crate::ui::Ui;

pub fn view(frame: &Frame, app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
    node(frame, app, cx, ui, &frame.layout.root, false)
}

/// `rail`: this node is a collapsed subtree standing as a narrow column.
fn node(frame: &Frame, app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui, node: &Node, rail: bool) -> El {
    match node {
        Node::Leaf(leaf) => leaf::view(frame, app, cx, ui, leaf, rail),
        Node::Split(split) => self::split(frame, app, cx, ui, split, rail),
    }
}

fn split(frame: &Frame, app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui, split: &Split, rail: bool) -> El {
    // A compact workbench draws only the side with chat in it.
    if let Some(only) = frame.only {
        let side = if split.first.contains_leaf(only) { &split.first } else { &split.second };
        return node(frame, app, cx, ui, side, false);
    }
    let direction = split.direction;
    // Collapsed groups standing as a rail stack down it, each as tall as
    // its buttons.
    if rail && split.first.all_collapsed() && split.second.all_collapsed() {
        let first = node(frame, app, cx, ui, &split.first, true);
        let second = node(frame, app, cx, ui, &split.second, true);
        let line = el().fill(ui.theme.border.hairline.into()).h(size::BORDER).w_full();
        return col()
            .w(limits::COLLAPSED_RAIL)
            .child(first)
            .child(line)
            .child(second)
            .key(format!("split-{}", split.id));
    }
    let (first_share, second_share) = match sizing::shares(&split.first, &split.second, direction, false) {
        // The terminal dock folded to its bar gives the room back.
        (Share::Ratio, Share::Ratio) => match (folded_dock(app, &split.first, direction), folded_dock(app, &split.second, direction)) {
            (Some(bar), _) => (Share::Fixed(bar), Share::Rest),
            (None, Some(bar)) => (Share::Rest, Share::Fixed(bar)),
            (None, None) => (Share::Ratio, Share::Ratio),
        },
        shares => shares,
    };
    // While editing, a strip shows its tab bar above its row.
    let grown = |share: Share, node: &Node| match share {
        Share::Fixed(points) if frame.editing && sizing::strip_height(node, direction).is_some() => {
            Share::Fixed(points + limits::TAB_BAR)
        }
        share => share,
    };
    let (first_share, second_share) = (grown(first_share, &split.first), grown(second_share, &split.second));
    let is_rail = |share: Share| {
        rail || (direction == Direction::Row && share == Share::Fixed(limits::COLLAPSED_RAIL))
    };
    let first = node(frame, app, cx, ui, &split.first, is_rail(first_share) && split.first.all_collapsed());
    let second = node(frame, app, cx, ui, &split.second, is_rail(second_share) && split.second.all_collapsed());
    let key = format!("split-{}", split.id);
    if (first_share, second_share) == (Share::Ratio, Share::Ratio) {
        return resizable(frame, ui, split, &key, first, second);
    }
    let sized = |child: El, share: Share| match (share, direction) {
        (Share::Fixed(points), Direction::Row) => child.w(points).h_full(),
        (Share::Fixed(points), Direction::Column) => child.h(points).w_full(),
        (_, Direction::Row) => child.grow(1.0).min_w(0.0).h_full(),
        (_, Direction::Column) => child.grow(1.0).min_h(0.0).w_full(),
    };
    let line = el().fill(ui.theme.border.hairline.into());
    let (bar, line) = match direction {
        Direction::Row => (row(), line.w(size::BORDER).h_full()),
        Direction::Column => (col(), line.h(size::BORDER).w_full()),
    };
    bar.w_full()
        .h_full()
        .child(sized(first, first_share))
        .child(line)
        .child(sized(second, second_share))
        .key(key)
}

/// The height of a group that is the terminal dock alone, stacked, while
/// the dock is folded to its bar with its own toggle.
fn folded_dock(app: &AppState, node: &Node, direction: Direction) -> Option<f32> {
    let Node::Leaf(leaf) = node else {
        return None;
    };
    let folded = direction == Direction::Column
        && leaf.panels == [PanelId::Terminal]
        && !leaf.shows_tabs()
        && !leaf.collapsed
        && !app.prefs.window.terminal_dock_open;
    folded.then_some(size::DOCK_BAR)
}

/// Two open subtrees with a handle between. The handle works only while
/// editing (see `seams::RESIZE_OUTSIDE_EDIT_MODE`); otherwise it is a line.
fn resizable(frame: &Frame, ui: &Ui, split: &Split, key: &str, first: El, second: El) -> El {
    let (axis, label) = match split.direction {
        Direction::Row => (SplitAxis::Horizontal, copy::RESIZE_COLUMNS),
        Direction::Column => (SplitAxis::Vertical, copy::RESIZE_ROWS),
    };
    let live = frame.editing || seams::RESIZE_OUTSIDE_EDIT_MODE;
    let (id, reset) = (split.id.clone(), split.id.clone());
    #[allow(clippy::cast_possible_truncation)]
    let ratio = split.ratio as f32;
    #[allow(clippy::cast_possible_truncation)]
    let even = limits::EVEN_RATIO as f32;
    SplitPane::new(axis, ratio, first, second)
        .key(key)
        .handle_key(format!("{key}-handle"))
        .label(label)
        .tab_stop(live)
        .disabled(!live)
        .handle_size(size::ICON_BUTTON)
        .divider_color(ui.theme.border.hairline.into())
        .hover_color(ui.theme.accent.fill.into())
        .active_color(ui.theme.accent.fill.into())
        .min_sizes(
            sizing::min_extent(&split.first, split.direction),
            sizing::min_extent(&split.second, split.direction),
        )
        .step(limits::RATIO_STEP, limits::RATIO_STEP_COARSE)
        .on_change(move |app: &mut AppState, ratio: f32| {
            update(app, Msg::Ratio { split: id.clone(), ratio });
        })
        .on_double_press(move |app: &mut AppState| {
            update(app, Msg::Ratio { split: reset.clone(), ratio: even });
        })
        .build(&ui.kit)
}
