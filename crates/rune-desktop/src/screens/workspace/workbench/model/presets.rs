//! The built-in layouts, and the list of presets a menu shows.

use super::panel::PanelId::{
    self, Changes, Chat, Checks, Files, Pr, Processes, Summary, Terminal,
};
use super::tree::{Direction, Display, Layout, Leaf, Node, Split};
use crate::domain::LayoutPresetId;
use crate::strings::workbench as copy;

/// One named layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub id: LayoutPresetId,
    pub name: String,
    /// Ships with the app; cannot be renamed, deleted or saved over.
    pub builtin: bool,
    pub layout: Layout,
}

/// The ids of the built-in presets. Shared with the daemon and Electron.
pub const CODE: &str = "code";
pub const WIDE: &str = "wide";
pub const REVIEW: &str = "review";
pub const WATCH: &str = "watch";

/// Builds a tree with ids `<prefix>-1`, `<prefix>-2`... in the order nodes
/// are made, so a built-in layout is the same tree every time.
struct Builder {
    prefix: &'static str,
    made: usize,
}

impl Builder {
    fn id(&mut self) -> String {
        self.made += 1;
        format!("{}-{}", self.prefix, self.made)
    }

    fn tabs(&mut self, panels: &[PanelId], active: usize) -> Node {
        Node::Leaf(Leaf {
            id: self.id(),
            panels: panels.to_vec(),
            active,
            display: Display::Tabs,
            collapsed: false,
        })
    }

    fn compact(&mut self, panel: PanelId) -> Node {
        Node::Leaf(Leaf {
            id: self.id(),
            panels: vec![panel],
            active: 0,
            display: Display::Compact,
            collapsed: false,
        })
    }

    fn split(&mut self, direction: Direction, first: Node, second: Node, ratio: f64) -> Node {
        Node::Split(Box::new(Split {
            id: self.id(),
            direction,
            first,
            second,
            ratio,
        }))
    }
}

/// Chat beside a column of the pull request bar, the inspector tabs and the
/// terminal. Also what stands in for a stored layout that cannot be read.
#[must_use]
#[allow(clippy::unreadable_literal)]
pub fn code_layout() -> Layout {
    let mut b = Builder { prefix: CODE, made: 0 };
    let chat = b.tabs(&[Chat], 0);
    let pr = b.compact(Pr);
    let inspector = b.tabs(&[Summary, Files, Changes, Checks], 2);
    let terminal = b.compact(Terminal);
    let lower = b.split(Direction::Column, inspector, terminal, 0.58);
    let side = b.split(Direction::Column, pr, lower, 0.1);
    Layout {
        root: b.split(Direction::Row, chat, side, 0.62),
    }
}

fn wide_layout() -> Layout {
    let mut b = Builder { prefix: WIDE, made: 0 };
    let chat = b.tabs(&[Chat], 0);
    let inspector = b.tabs(&[Summary, Files, Changes, Checks], 1);
    Layout {
        root: b.split(Direction::Row, chat, inspector, 0.72),
    }
}

fn review_layout() -> Layout {
    let mut b = Builder { prefix: REVIEW, made: 0 };
    let diff = b.tabs(&[Changes, Files], 0);
    let pr = b.compact(Pr);
    let chat = b.tabs(&[Chat, Checks], 0);
    let side = b.split(Direction::Column, pr, chat, 0.12);
    Layout {
        root: b.split(Direction::Row, diff, side, 0.55),
    }
}

fn watch_layout() -> Layout {
    let mut b = Builder { prefix: WATCH, made: 0 };
    let chat = b.tabs(&[Chat], 0);
    let checks = b.tabs(&[Checks, Processes], 0);
    let top = b.split(Direction::Row, chat, checks, 0.6);
    let terminal = b.compact(Terminal);
    Layout {
        root: b.split(Direction::Column, top, terminal, 0.7),
    }
}

/// The four layouts that ship with the app, in menu order.
#[must_use]
pub fn builtins() -> Vec<Preset> {
    [
        (CODE, copy::PRESET_CODE, code_layout()),
        (WIDE, copy::PRESET_WIDE, wide_layout()),
        (REVIEW, copy::PRESET_REVIEW, review_layout()),
        (WATCH, copy::PRESET_WATCH, watch_layout()),
    ]
    .into_iter()
    .map(|(id, name, layout)| Preset {
        id: LayoutPresetId(id.to_owned()),
        name: name.to_owned(),
        builtin: true,
        layout,
    })
    .collect()
}

/// Whether `id` names a built-in. The daemon compares without case, so this
/// does too.
#[must_use]
pub fn is_builtin(id: &str) -> bool {
    [CODE, WIDE, REVIEW, WATCH]
        .iter()
        .any(|builtin| builtin.eq_ignore_ascii_case(id))
}

/// Put `presets` in menu order: the built-ins as they ship, then the saved
/// ones by name.
pub fn order(presets: &mut [Preset]) {
    let rank = |preset: &Preset| {
        [CODE, WIDE, REVIEW, WATCH]
            .iter()
            .position(|id| preset.builtin && *id == preset.id.0)
    };
    presets.sort_by(|a, b| match (rank(a), rank(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => (a.name.to_lowercase(), &a.id.0).cmp(&(b.name.to_lowercase(), &b.id.0)),
    });
}

/// `wanted`, or `wanted` with the lowest number that makes it unlike every
/// name in `taken`.
#[must_use]
pub fn free_name(wanted: &str, taken: &[&str]) -> String {
    let is_free = |name: &str| !taken.iter().any(|have| have.eq_ignore_ascii_case(name));
    if is_free(wanted) {
        return wanted.to_owned();
    }
    let mut number = 2_usize;
    loop {
        let name = copy::numbered(wanted, number);
        if is_free(&name) {
            return name;
        }
        number += 1;
    }
}
