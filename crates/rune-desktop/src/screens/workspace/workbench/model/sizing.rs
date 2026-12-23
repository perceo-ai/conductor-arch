//! How small a subtree may get, and what a split's children are given.

use super::limits::{COLLAPSED_HEADER, COLLAPSED_RAIL};
use super::panel::PanelKind;
use super::tree::{Direction, Display, Node};

/// The points a collapsed subtree keeps along `direction`.
#[must_use]
pub const fn collapsed_extent(direction: Direction) -> f32 {
    match direction {
        Direction::Row => COLLAPSED_RAIL,
        Direction::Column => COLLAPSED_HEADER,
    }
}

/// The points `node` needs along `direction`.
///
/// A leaf's panels share one box, so it needs the largest of them. A split
/// across the axis stacks its children the other way, so it too needs the
/// larger. A split along the axis lays them out in the dimension being
/// divided, so it needs their sum. A collapsed subtree needs only its bar.
#[must_use]
pub fn min_extent(node: &Node, direction: Direction) -> f32 {
    if node.all_collapsed() {
        return collapsed_extent(direction);
    }
    match node {
        Node::Leaf(leaf) => leaf
            .panels
            .iter()
            .map(|panel| match direction {
                Direction::Row => panel.min_width(),
                Direction::Column => panel.min_height(),
            })
            .fold(0.0, f32::max),
        Node::Split(split) => {
            let first = min_extent(&split.first, direction);
            let second = min_extent(&split.second, direction);
            if split.direction == direction {
                first + second
            } else {
                first.max(second)
            }
        }
    }
}

/// The fixed height of a strip: a chrome-only leaf stacked in a column is
/// exactly as tall as its row, whatever the split's ratio says.
#[must_use]
pub fn strip_height(node: &Node, direction: Direction) -> Option<f32> {
    let Node::Leaf(leaf) = node else {
        return None;
    };
    let is_strip = direction == Direction::Column
        && leaf.display == Display::Compact
        && !leaf.collapsed
        && leaf
            .panels
            .iter()
            .all(|panel| panel.kind() == PanelKind::Strip);
    is_strip.then(|| {
        leaf.panels
            .iter()
            .map(|panel| panel.min_height())
            .fold(0.0, f32::max)
    })
}

/// What one child of a split is given along the split's axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Share {
    /// Exactly this many points.
    Fixed(f32),
    /// Whatever the fixed sibling leaves.
    Rest,
    /// Its share by the split's ratio, which a handle can change.
    Ratio,
}

/// How a split divides its box between its two children. `compact` ignores
/// collapse: the one child on screen is the chat column.
#[must_use]
pub fn shares(first: &Node, second: &Node, direction: Direction, compact: bool) -> (Share, Share) {
    let fixed = |node: &Node| {
        if !compact && node.all_collapsed() {
            Some(collapsed_extent(direction))
        } else {
            strip_height(node, direction)
        }
    };
    match (fixed(first), fixed(second)) {
        (Some(points), _) => (Share::Fixed(points), Share::Rest),
        (None, Some(points)) => (Share::Rest, Share::Fixed(points)),
        (None, None) => (Share::Ratio, Share::Ratio),
    }
}
