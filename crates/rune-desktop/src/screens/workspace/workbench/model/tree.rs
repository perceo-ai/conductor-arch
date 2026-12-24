//! The shape of a layout.

use super::panel::{PanelId, PanelKind};

/// Which way a split divides its space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Side by side.
    Row,
    /// Stacked.
    Column,
}

/// Whether a leaf shows a tab bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Tabs,
    /// No tab bar while the leaf holds one panel: the panel is its own
    /// chrome (the pull request bar, the terminal).
    Compact,
}

impl Display {
    /// How a leaf made for `panel` alone is drawn.
    #[must_use]
    pub const fn for_panel(panel: PanelId) -> Self {
        match panel.kind() {
            PanelKind::Tab => Self::Tabs,
            PanelKind::Strip | PanelKind::Dock => Self::Compact,
        }
    }
}

/// A tab group: one or more panels, one of them showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    pub id: String,
    pub panels: Vec<PanelId>,
    /// Index into `panels` of the one showing.
    pub active: usize,
    pub display: Display,
    /// Folded down to its tab bar.
    pub collapsed: bool,
}

impl Leaf {
    /// The panel showing.
    #[must_use]
    pub fn active_panel(&self) -> Option<PanelId> {
        let last = self.panels.len().saturating_sub(1);
        self.panels.get(self.active.min(last)).copied()
    }

    /// Whether the leaf draws one tab per panel. A group of one has no tab
    /// bar, whatever its display says: a lone tab chooses between nothing,
    /// and over the chat it was a second "Chat" header above the chat's own
    /// tabs. Electron hid it the same way (`.workbench-tablist-single`).
    #[must_use]
    pub fn shows_tabs(&self) -> bool {
        self.panels.len() > 1
    }
}

/// Two subtrees sharing a box.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    pub id: String,
    pub direction: Direction,
    pub first: Node,
    pub second: Node,
    /// The first child's share of the box.
    pub ratio: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Leaf(Leaf),
    Split(Box<Split>),
}

impl Node {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Leaf(leaf) => &leaf.id,
            Self::Split(split) => &split.id,
        }
    }

    /// Every leaf under this node, first child first.
    #[must_use]
    pub fn leaves(&self) -> Vec<&Leaf> {
        let mut found = Vec::new();
        self.collect(&mut found);
        found
    }

    fn collect<'a>(&'a self, found: &mut Vec<&'a Leaf>) {
        match self {
            Self::Leaf(leaf) => found.push(leaf),
            Self::Split(split) => {
                split.first.collect(found);
                split.second.collect(found);
            }
        }
    }

    pub(super) fn each_leaf_mut(&mut self, visit: &mut dyn FnMut(&mut Leaf)) {
        match self {
            Self::Leaf(leaf) => visit(leaf),
            Self::Split(split) => {
                split.first.each_leaf_mut(visit);
                split.second.each_leaf_mut(visit);
            }
        }
    }

    pub(super) fn split_mut(&mut self, id: &str) -> Option<&mut Split> {
        match self {
            Self::Leaf(_) => None,
            Self::Split(split) => {
                if split.id == id {
                    Some(split)
                } else if split.first.has_node(id) {
                    split.first.split_mut(id)
                } else {
                    split.second.split_mut(id)
                }
            }
        }
    }

    fn has_node(&self, id: &str) -> bool {
        let mut ids = Vec::new();
        self.ids(&mut ids);
        ids.contains(&id)
    }

    /// Whether nothing under this node is open, so it takes only the room
    /// of a tab bar.
    #[must_use]
    pub fn all_collapsed(&self) -> bool {
        self.leaves().iter().all(|leaf| leaf.collapsed)
    }

    #[must_use]
    pub fn contains_leaf(&self, id: &str) -> bool {
        self.leaves().iter().any(|leaf| leaf.id == id)
    }

    /// Every node id under this node, splits included.
    pub(super) fn ids<'a>(&'a self, found: &mut Vec<&'a str>) {
        found.push(self.id());
        if let Self::Split(split) = self {
            split.first.ids(found);
            split.second.ids(found);
        }
    }
}

/// One workbench arrangement.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub root: Node,
}

impl Layout {
    #[must_use]
    pub fn leaves(&self) -> Vec<&Leaf> {
        self.root.leaves()
    }

    #[must_use]
    pub fn leaf(&self, id: &str) -> Option<&Leaf> {
        self.leaves().into_iter().find(|leaf| leaf.id == id)
    }

    /// The leaf holding `panel`.
    #[must_use]
    pub fn leaf_of(&self, panel: PanelId) -> Option<&Leaf> {
        self.leaves()
            .into_iter()
            .find(|leaf| leaf.panels.contains(&panel))
    }

    /// Every panel in the tree, in tree order.
    #[must_use]
    pub fn visible(&self) -> Vec<PanelId> {
        self.leaves()
            .into_iter()
            .flat_map(|leaf| leaf.panels.iter().copied())
            .collect()
    }

    /// Every panel not in the tree, in registry order.
    #[must_use]
    pub fn hidden(&self) -> Vec<PanelId> {
        let visible = self.visible();
        PanelId::ALL
            .into_iter()
            .filter(|panel| !visible.contains(panel))
            .collect()
    }

    /// The leaf the "side panel" toggle folds: the last one without chat.
    #[must_use]
    pub fn side_leaf(&self) -> Option<&Leaf> {
        self.leaves()
            .into_iter()
            .rfind(|leaf| !leaf.panels.contains(&PanelId::Chat))
    }

    /// An id no node has. Electron built ids from the clock; this is the
    /// lowest free number, so the same edits give the same tree.
    pub(super) fn fresh_id(&self, also_taken: Option<&str>) -> String {
        let mut taken = Vec::new();
        self.root.ids(&mut taken);
        let mut number = 1_usize;
        loop {
            let id = format!("n{number}");
            if !taken.contains(&id.as_str()) && also_taken != Some(id.as_str()) {
                return id;
            }
            number += 1;
        }
    }
}
