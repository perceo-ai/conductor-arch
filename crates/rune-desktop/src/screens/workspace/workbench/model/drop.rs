//! Where a dragged panel would land. Pure geometry: the view measures, this
//! decides.

use super::limits::{DROP_CARET, EDGE_FRACTION, MIN_SPLIT_AXIS};

/// A side of a leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];
}

/// Where in a leaf a panel goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Among the leaf's tabs, before the tab now at this index.
    Tab(usize),
    /// In a new leaf taking this half of the leaf's box.
    Edge(Edge),
}

/// A destination for a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drop {
    pub leaf: String,
    pub place: Place,
}

/// A box in window points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// From `cx.layout`'s `[x, y, w, h]`.
    #[must_use]
    pub const fn from_layout(layout: [f32; 4]) -> Self {
        let [x, y, w, h] = layout;
        Self { x, y, w, h }
    }

    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// One leaf as measured on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafRect {
    pub leaf: String,
    pub rect: Rect,
    /// The height of the leaf's tab bar; all of a collapsed leaf.
    pub tab_bar: f32,
    /// Each tab's left edge and width, in window points.
    pub tabs: Vec<(f32, f32)>,
}

impl LeafRect {
    fn over_tab_bar(&self, y: f32) -> bool {
        y <= self.rect.y + self.tab_bar
    }

    /// The insertion index for a pointer at `x`: before the first tab whose
    /// middle is right of the pointer, or after the last.
    fn tab_index(&self, x: f32) -> usize {
        self.tabs
            .iter()
            .position(|(left, width)| x < left + width / 2.0)
            .unwrap_or(self.tabs.len())
    }
}

/// The drop a pointer at (`x`, `y`) means.
///
/// Over a tab bar it inserts among the tabs. Over the body, the middle half
/// of each axis joins the leaf's tabs at the end; nearer an edge it splits
/// off that edge. The nearer edge is judged by share of the axis, not
/// points, so a wide short leaf is not all left and right; a tie goes
/// horizontal. An axis too short for two panes offers no split.
#[must_use]
pub fn resolve(leaves: &[LeafRect], x: f32, y: f32) -> Option<Drop> {
    let hit = leaves.iter().find(|leaf| leaf.rect.contains(x, y))?;
    let drop = |place| Drop {
        leaf: hit.leaf.clone(),
        place,
    };
    if hit.over_tab_bar(y) {
        return Some(drop(Place::Tab(hit.tab_index(x))));
    }
    let body_top = hit.rect.y + hit.tab_bar;
    let body_height = (hit.rect.h - hit.tab_bar).max(1.0);
    let across = (x - hit.rect.x) / hit.rect.w.max(1.0);
    let down = (y - body_top) / body_height;
    let near_x = across.min(1.0 - across);
    let near_y = down.min(1.0 - down);
    let outside_x = hit.rect.w >= MIN_SPLIT_AXIS && near_x < EDGE_FRACTION;
    let outside_y = body_height >= MIN_SPLIT_AXIS && near_y < EDGE_FRACTION;
    let half = 0.5;
    Some(drop(match (outside_x, outside_y) {
        (false, false) => Place::Tab(hit.tabs.len()),
        (true, false) => Place::Edge(if across < half { Edge::Left } else { Edge::Right }),
        (false, true) => Place::Edge(if down < half { Edge::Top } else { Edge::Bottom }),
        (true, true) if near_x <= near_y => {
            Place::Edge(if across < half { Edge::Left } else { Edge::Right })
        }
        (true, true) => Place::Edge(if down < half { Edge::Top } else { Edge::Bottom }),
    }))
}

/// The box a panel dropped at `place` would take.
#[must_use]
pub fn preview(target: &LeafRect, place: Place) -> Rect {
    let Rect { x, y, w, h } = target.rect;
    let half = 2.0;
    match place {
        Place::Tab(_) => Rect {
            x,
            y: y + target.tab_bar,
            w,
            h: (h - target.tab_bar).max(0.0),
        },
        Place::Edge(Edge::Left) => Rect { x, y, w: w / half, h },
        Place::Edge(Edge::Right) => Rect {
            x: x + w / half,
            y,
            w: w / half,
            h,
        },
        Place::Edge(Edge::Top) => Rect { x, y, w, h: h / half },
        Place::Edge(Edge::Bottom) => Rect {
            x,
            y: y + h / half,
            w,
            h: h / half,
        },
    }
}

/// The mark in the tab bar showing where the tab would go, for a drop the
/// pointer made over the tab bar. `None` for a split or a drop on the body.
#[must_use]
pub fn caret(target: &LeafRect, place: Place, pointer_y: f32) -> Option<Rect> {
    let Place::Tab(index) = place else {
        return None;
    };
    if !target.over_tab_bar(pointer_y) {
        return None;
    }
    let x = match target.tabs.get(index) {
        Some((left, _)) => *left,
        None => target
            .tabs
            .last()
            .map_or(target.rect.x, |(left, width)| left + width),
    };
    Some(Rect {
        x,
        y: target.rect.y,
        w: DROP_CARET,
        h: target.tab_bar,
    })
}
