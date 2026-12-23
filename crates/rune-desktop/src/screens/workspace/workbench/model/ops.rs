//! Every change to a layout. Each returns whether anything changed, so a
//! caller can skip saving a change that was not one.

use super::drop::{Drop, Edge, Place};
use super::limits::{EVEN_RATIO, MIN_RATIO, RATIO_DECIMALS};
use super::panel::PanelId;
use super::tree::{Direction, Display, Layout, Leaf, Node, Split};

/// Keep a ratio inside what a split allows, at the stored precision.
#[must_use]
pub fn clamp_ratio(ratio: f64) -> f64 {
    let ratio = if ratio.is_finite() { ratio } else { EVEN_RATIO };
    ratio.clamp(MIN_RATIO, 1.0 - MIN_RATIO)
}

/// Round a ratio a handle reported to the stored precision.
#[must_use]
pub fn round_ratio(ratio: f64) -> f64 {
    (ratio * RATIO_DECIMALS).round() / RATIO_DECIMALS
}

/// Drop empty leaves, and replace a split left with one child by that child.
fn prune(node: Node) -> Option<Node> {
    match node {
        Node::Leaf(leaf) => (!leaf.panels.is_empty()).then_some(Node::Leaf(leaf)),
        Node::Split(split) => {
            let Split {
                id,
                direction,
                first,
                second,
                ratio,
            } = *split;
            match (prune(first), prune(second)) {
                (Some(first), Some(second)) => Some(Node::Split(Box::new(Split {
                    id,
                    direction,
                    first,
                    second,
                    ratio,
                }))),
                (first, second) => first.or(second),
            }
        }
    }
}

/// Replace the leaf `id` with what `replace` makes of it.
fn rewrite(node: Node, id: &str, replace: &dyn Fn(Leaf) -> Node) -> Node {
    match node {
        Node::Leaf(leaf) if leaf.id == id => replace(leaf),
        Node::Leaf(leaf) => Node::Leaf(leaf),
        Node::Split(split) => {
            let Split {
                id: split_id,
                direction,
                first,
                second,
                ratio,
            } = *split;
            Node::Split(Box::new(Split {
                id: split_id,
                direction,
                first: rewrite(first, id, replace),
                second: rewrite(second, id, replace),
                ratio,
            }))
        }
    }
}

impl Layout {
    fn leaf_mut(&mut self, id: &str, change: impl FnOnce(&mut Leaf)) {
        let mut change = Some(change);
        self.root.each_leaf_mut(&mut |leaf| {
            if leaf.id == id
                && let Some(change) = change.take()
            {
                change(leaf);
            }
        });
    }

    /// The tree with `panel` taken out, or `None` when that would leave no
    /// panel at all.
    fn without(&self, panel: PanelId) -> Option<Self> {
        let mut next = self.clone();
        next.root.each_leaf_mut(&mut |leaf| {
            if leaf.panels.contains(&panel) {
                leaf.panels.retain(|have| *have != panel);
                leaf.active = leaf.active.min(leaf.panels.len().saturating_sub(1));
            }
        });
        prune(next.root).map(|root| Self { root })
    }

    /// Whether `panel` can be hidden: the last panel on screen cannot.
    #[must_use]
    pub fn can_hide(&self, panel: PanelId) -> bool {
        self.visible().iter().any(|have| *have != panel)
    }

    /// Take `panel` out of the tree. The last panel stays: there must always
    /// be something to draw.
    pub fn remove_panel(&mut self, panel: PanelId) -> bool {
        if !self.visible().contains(&panel) {
            return false;
        }
        let Some(next) = self.without(panel) else {
            return false;
        };
        *self = next;
        self.ensure_open();
        true
    }

    /// Where a panel with no stated destination goes: the leaf that is
    /// already a tab group, the fullest of those, the later on a tie. That is
    /// the inspector column in every built-in layout, never the chat column.
    fn default_host(&self) -> Option<String> {
        let rank = |leaf: &Leaf| (leaf.display == Display::Tabs, leaf.panels.len());
        self.leaves()
            .into_iter()
            .reduce(|best, candidate| {
                if rank(candidate) >= rank(best) {
                    candidate
                } else {
                    best
                }
            })
            .map(|leaf| leaf.id.clone())
    }

    /// Put a hidden panel back, in `leaf` or the default host. The leaf is
    /// opened so the panel is not added out of sight; its showing tab is
    /// left alone.
    pub fn add_panel(&mut self, panel: PanelId, leaf: Option<&str>) -> bool {
        if self.visible().contains(&panel) {
            return false;
        }
        let Some(target) = leaf.map(str::to_owned).or_else(|| self.default_host()) else {
            return false;
        };
        if self.leaf(&target).is_none() {
            return false;
        }
        self.leaf_mut(&target, |leaf| {
            leaf.panels.push(panel);
            leaf.collapsed = false;
        });
        true
    }

    /// Show `panel`: add it if hidden, select its tab, open its leaf.
    pub fn activate_panel(&mut self, panel: PanelId) -> bool {
        let added = self.add_panel(panel, None);
        let Some(leaf) = self.leaf_of(panel) else {
            return added;
        };
        let Some(index) = leaf.panels.iter().position(|have| *have == panel) else {
            return added;
        };
        if leaf.active == index && !leaf.collapsed {
            return added;
        }
        let id = leaf.id.clone();
        self.leaf_mut(&id, |leaf| {
            leaf.active = index;
            leaf.collapsed = false;
        });
        true
    }

    /// Fold a leaf to its tab bar, or open it. The last open leaf stays
    /// open.
    pub fn set_collapsed(&mut self, leaf: &str, collapsed: bool) -> bool {
        let Some(target) = self.leaf(leaf) else {
            return false;
        };
        if target.collapsed == collapsed {
            return false;
        }
        let open = self.leaves().iter().filter(|leaf| !leaf.collapsed).count();
        if collapsed && open <= 1 {
            return false;
        }
        self.leaf_mut(leaf, |leaf| leaf.collapsed = collapsed);
        true
    }

    /// Give a split's first child this share.
    pub fn set_ratio(&mut self, split: &str, ratio: f64) -> bool {
        let ratio = clamp_ratio(round_ratio(ratio));
        match self.root.split_mut(split) {
            #[allow(clippy::float_cmp)]
            Some(split) if split.ratio != ratio => {
                split.ratio = ratio;
                true
            }
            _ => false,
        }
    }

    /// Move `panel` to where `drop` says: into a leaf's tabs at an index, or
    /// into a new leaf split off one of a leaf's edges.
    pub fn apply_drop(&mut self, drop: &Drop, panel: PanelId) -> bool {
        let Some(target) = self.leaf(&drop.leaf) else {
            return false;
        };
        if let Place::Tab(index) = drop.place
            && target.panels.contains(&panel)
        {
            return self.reorder(&drop.leaf, panel, index);
        }
        let Some(mut next) = self.without(panel) else {
            return false;
        };
        // The target is gone when the panel was alone in it.
        if next.leaf(&drop.leaf).is_none() {
            return false;
        }
        match drop.place {
            Place::Tab(index) => next.leaf_mut(&drop.leaf, |leaf| {
                let index = index.min(leaf.panels.len());
                leaf.panels.insert(index, panel);
                leaf.active = index;
                // A drop onto a collapsed leaf opens it, or the panel just
                // placed would be nowhere on screen.
                leaf.collapsed = false;
            }),
            Place::Edge(edge) => {
                let leaf_id = next.fresh_id(None);
                let split_id = next.fresh_id(Some(&leaf_id));
                let root = rewrite(next.root, &drop.leaf, &|target| {
                    let moved = Node::Leaf(Leaf {
                        id: leaf_id.clone(),
                        panels: vec![panel],
                        active: 0,
                        display: Display::for_panel(panel),
                        collapsed: false,
                    });
                    let target = Node::Leaf(target);
                    let (first, second) = if edge.is_before() {
                        (moved, target)
                    } else {
                        (target, moved)
                    };
                    Node::Split(Box::new(Split {
                        id: split_id.clone(),
                        direction: edge.direction(),
                        first,
                        second,
                        ratio: EVEN_RATIO,
                    }))
                });
                next = Self { root };
            }
        }
        *self = next;
        self.ensure_open();
        true
    }

    /// Move `panel` to `index` among the tabs of the leaf it is already in.
    fn reorder(&mut self, leaf: &str, panel: PanelId, index: usize) -> bool {
        let Some(target) = self.leaf(leaf) else {
            return false;
        };
        let mut panels: Vec<PanelId> = target
            .panels
            .iter()
            .copied()
            .filter(|have| *have != panel)
            .collect();
        let index = index.min(panels.len());
        panels.insert(index, panel);
        if !target.collapsed && panels == target.panels {
            return false;
        }
        self.leaf_mut(leaf, |leaf| {
            leaf.panels = panels;
            leaf.active = index;
            leaf.collapsed = false;
        });
        true
    }

    /// Open the first leaf when none is open: there must be somewhere to
    /// draw.
    pub(super) fn ensure_open(&mut self) {
        if self.leaves().iter().any(|leaf| !leaf.collapsed) {
            return;
        }
        let mut first = true;
        self.root.each_leaf_mut(&mut |leaf| {
            if std::mem::take(&mut first) {
                leaf.collapsed = false;
            }
        });
    }

    /// Where a keyboard move would put `panel`, or `None` when it cannot go
    /// that way.
    #[must_use]
    pub fn keyboard_drop(&self, panel: PanelId, step: Move) -> Option<Drop> {
        let leaves = self.leaves();
        let at = leaves
            .iter()
            .position(|leaf| leaf.panels.contains(&panel))?;
        let leaf = leaves.get(at)?;
        let index = leaf.panels.iter().position(|have| *have == panel)?;
        let place = |leaf: &Leaf, place| Drop {
            leaf: leaf.id.clone(),
            place,
        };
        match step {
            Move::Earlier => (index > 0).then(|| place(leaf, Place::Tab(index - 1))),
            Move::Later => {
                (index + 1 < leaf.panels.len()).then(|| place(leaf, Place::Tab(index + 1)))
            }
            Move::PreviousGroup => {
                let target = leaves.get(at.checked_sub(1)?)?;
                Some(place(target, Place::Tab(target.panels.len())))
            }
            Move::NextGroup => {
                let target = leaves.get(at + 1)?;
                Some(place(target, Place::Tab(target.panels.len())))
            }
            // A panel alone in its leaf has nothing to split away from.
            Move::Split(edge) => (leaf.panels.len() > 1).then(|| place(leaf, Place::Edge(edge))),
        }
    }
}

/// A move a person can make without a pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    /// One tab towards the start of its group.
    Earlier,
    /// One tab towards the end of its group.
    Later,
    /// To the end of the group before this one.
    PreviousGroup,
    /// To the end of the group after this one.
    NextGroup,
    /// Into a new group on this side of its own.
    Split(Edge),
}

impl Edge {
    pub(super) const fn direction(self) -> Direction {
        match self {
            Self::Left | Self::Right => Direction::Row,
            Self::Top | Self::Bottom => Direction::Column,
        }
    }

    /// Whether the new leaf comes first in the split.
    pub(super) const fn is_before(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}
