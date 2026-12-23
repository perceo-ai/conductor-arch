//! The stored form of a layout, which Electron clients read and write too.
//!
//! A preset record carries `layout_json`: `{"version":2,"root":<node>}`, with
//! a leaf as `{"type":"leaf","id","panels","active","display","collapsed"}`
//! and a split as `{"type":"split","id","direction","children":[a,b],"ratio"}`.
//! Field order and number formatting match what Electron writes, so a layout
//! read and written back is the same text. `hidden_json` is the list of
//! panels not in the tree; it is written for Electron and never read.

use archductor_core::layout_presets::LayoutPreset as Record;
use serde::{Deserialize, Deserializer, Serialize};

use super::ops::clamp_ratio;
use super::panel::PanelId;
use super::presets::{self, Preset};
use super::tree::{Direction, Display, Layout, Leaf, Node, Split};
use crate::domain::LayoutPresetId;

/// The only layout version there is. Version 1 (named regions) has no
/// migration: it loads as the Code layout.
const VERSION: u64 = 2;

#[derive(Serialize, Deserialize)]
struct WireLayout {
    version: u64,
    root: WireNode,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum WireNode {
    Leaf {
        id: String,
        panels: Vec<String>,
        #[serde(deserialize_with = "whole_number")]
        active: usize,
        display: WireDisplay,
        collapsed: bool,
    },
    Split {
        id: String,
        direction: WireDirection,
        children: Vec<WireNode>,
        ratio: f64,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WireDisplay {
    Tabs,
    Compact,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WireDirection {
    Row,
    Column,
}

/// JavaScript has one number type, so an index may arrive as `2.0` or `-1`.
fn whole_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    let number = f64::deserialize(deserializer)?;
    if !number.is_finite() {
        return Err(serde::de::Error::custom("not a finite number"));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(number.max(0.0) as usize)
}

/// A layout read from storage.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub layout: Layout,
    /// The stored value could not be used at all and the Code layout stands
    /// in for it. Repairs that keep the stored tree leave this false.
    pub replaced: bool,
}

/// Read a stored layout, repairing what can be repaired: panels this build
/// does not know and panels listed twice are dropped, leaves that empties
/// are removed, ratios and indexes are brought into range, a tree with no
/// open leaf has its first opened, and a node id used twice is replaced.
/// Never fails: anything else loads as the Code layout, flagged.
#[must_use]
pub fn read(json: &str) -> Loaded {
    let fallback = || Loaded {
        layout: presets::code_layout(),
        replaced: true,
    };
    let Ok(wire) = serde_json::from_str::<WireLayout>(json) else {
        return fallback();
    };
    if wire.version != VERSION {
        return fallback();
    }
    let mut seen = Vec::new();
    let Some(Kept::Node(root)) = node_from(wire.root, &mut seen) else {
        return fallback();
    };
    let mut layout = Layout { root };
    layout.ensure_open();
    unique_ids(&mut layout);
    Loaded {
        layout,
        replaced: false,
    }
}

/// What reading a well-formed node leaves.
enum Kept {
    Node(Node),
    /// None of its panels are known, or all are already placed.
    Nothing,
}

/// `None` for a malformed node.
fn node_from(wire: WireNode, seen: &mut Vec<PanelId>) -> Option<Kept> {
    match wire {
        WireNode::Leaf {
            id,
            panels,
            active,
            display,
            collapsed,
        } => {
            let panels: Vec<PanelId> = panels
                .iter()
                .filter_map(|panel| PanelId::from_id(panel))
                .filter(|panel| {
                    let new = !seen.contains(panel);
                    seen.push(*panel);
                    new
                })
                .collect();
            if panels.is_empty() {
                return Some(Kept::Nothing);
            }
            Some(Kept::Node(Node::Leaf(Leaf {
                id,
                active: active.min(panels.len() - 1),
                panels,
                display: match display {
                    WireDisplay::Tabs => Display::Tabs,
                    WireDisplay::Compact => Display::Compact,
                },
                collapsed,
            })))
        }
        WireNode::Split {
            id,
            direction,
            children,
            ratio,
        } => {
            let [first, second] = <[WireNode; 2]>::try_from(children).ok()?;
            let first = node_from(first, seen)?;
            let second = node_from(second, seen)?;
            Some(match (first, second) {
                (Kept::Node(first), Kept::Node(second)) => Kept::Node(Node::Split(Box::new(Split {
                    id,
                    direction: match direction {
                        WireDirection::Row => Direction::Row,
                        WireDirection::Column => Direction::Column,
                    },
                    first,
                    second,
                    ratio: clamp_ratio(ratio),
                }))),
                (Kept::Nothing, other) | (other, Kept::Nothing) => other,
            })
        }
    }
}

/// Give a fresh id to any node whose id an earlier node already has.
fn unique_ids(layout: &mut Layout) {
    fn visit(node: &mut Node, seen: &mut Vec<String>, fresh: &mut dyn FnMut(&[String]) -> String) {
        let id = match node {
            Node::Leaf(leaf) => &mut leaf.id,
            Node::Split(split) => &mut split.id,
        };
        if seen.contains(id) {
            *id = fresh(seen);
        }
        seen.push(id.clone());
        if let Node::Split(split) = node {
            visit(&mut split.first, seen, fresh);
            visit(&mut split.second, seen, fresh);
        }
    }
    let mut taken = Vec::new();
    layout.root.ids(&mut taken);
    let taken: Vec<String> = taken.into_iter().map(str::to_owned).collect();
    let mut number = 0_usize;
    let mut fresh = |seen: &[String]| loop {
        number += 1;
        let id = format!("n{number}");
        if !taken.contains(&id) && !seen.contains(&id) {
            return id;
        }
    };
    visit(&mut layout.root, &mut Vec::new(), &mut fresh);
}

fn node_to(node: &Node) -> WireNode {
    match node {
        Node::Leaf(leaf) => WireNode::Leaf {
            id: leaf.id.clone(),
            panels: leaf.panels.iter().map(|panel| panel.id().to_owned()).collect(),
            active: leaf.active,
            display: match leaf.display {
                Display::Tabs => WireDisplay::Tabs,
                Display::Compact => WireDisplay::Compact,
            },
            collapsed: leaf.collapsed,
        },
        Node::Split(split) => WireNode::Split {
            id: split.id.clone(),
            direction: match split.direction {
                Direction::Row => WireDirection::Row,
                Direction::Column => WireDirection::Column,
            },
            children: vec![node_to(&split.first), node_to(&split.second)],
            ratio: split.ratio,
        },
    }
}

/// The text to store for `layout`.
#[must_use]
pub fn write(layout: &Layout) -> String {
    let wire = WireLayout {
        version: VERSION,
        root: node_to(&layout.root),
    };
    // Strings, numbers and booleans always serialize.
    serde_json::to_string(&wire).unwrap_or_default()
}

/// The text to store for the panels `layout` leaves out.
#[must_use]
pub fn write_hidden(layout: &Layout) -> String {
    let hidden: Vec<&str> = layout.hidden().into_iter().map(PanelId::id).collect();
    serde_json::to_string(&hidden).unwrap_or_default()
}

/// A preset from the daemon's record of it, and whether its stored layout
/// had to be replaced.
#[must_use]
pub fn from_record(record: &Record) -> (Preset, bool) {
    let loaded = read(&record.layout_json);
    let preset = Preset {
        id: LayoutPresetId(record.id.clone()),
        name: record.name.clone(),
        builtin: false,
        layout: loaded.layout,
    };
    (preset, loaded.replaced)
}

/// The record to save for `preset`. The daemon stamps the times itself.
#[must_use]
pub fn to_record(preset: &Preset) -> Record {
    Record {
        id: preset.id.0.clone(),
        name: preset.name.clone(),
        builtin: false,
        layout_json: write(&preset.layout),
        hidden_json: write_hidden(&preset.layout),
        created_at: String::new(),
        updated_at: String::new(),
    }
}
