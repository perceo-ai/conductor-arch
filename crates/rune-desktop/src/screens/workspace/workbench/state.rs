//! What the workbench remembers while the app runs.

use std::collections::{BTreeMap, BTreeSet};

use super::model::drop::Rect;
use super::model::{Drop, Layout, PanelId, Preset, presets};
use crate::domain::{LayoutPresetId, WorkspaceFacts};
use crate::daemon::DaemonError;
use crate::state::{AppState, Deadline};

/// An edit session: what the layout was when it began, to go back to.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub snapshot: Layout,
}

/// Where a panel being dragged would land right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub drop: Drop,
    /// The box the panel would take, in window points.
    pub preview: Rect,
    /// The mark between two tabs, for a drop on a tab bar.
    pub caret: Option<Rect>,
}

/// A panel drag in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub panel: PanelId,
    pub target: Option<Target>,
}

/// Saves to the daemon: one at a time, the rest waiting their turn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Saving {
    pub in_flight: Option<LayoutPresetId>,
    /// The newest version of each preset still to save.
    pub queued: Vec<Preset>,
}

impl Saving {
    /// Whether `id` has a change the daemon has not confirmed.
    #[must_use]
    pub fn pending(&self, id: &LayoutPresetId) -> bool {
        self.in_flight.as_ref() == Some(id) || self.queued.iter().any(|preset| preset.id == *id)
    }
}

/// How far reading the saved presets has got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Catalog {
    /// Not asked for yet. The built-ins are usable meanwhile.
    #[default]
    Unread,
    Reading,
    Ready,
}

pub struct State {
    /// The built-ins, then the saved presets by name. Each holds its layout
    /// as this window shows it.
    pub presets: Vec<Preset>,
    pub catalog: Catalog,
    /// The wait before the saved presets are asked for again, after a read
    /// the daemon was too slow or too far away to answer.
    pub retry: Deadline,
    /// How many such reads have missed in a row.
    pub misses: u32,
    /// The failure the person was last told of, so the same one is not said
    /// on every visit. `None` once a read succeeds.
    pub told: Option<DaemonError>,
    /// Each repository's default preset, once read; `None` when it has none.
    pub defaults: BTreeMap<String, Option<LayoutPresetId>>,
    /// The repositories whose default is being read right now.
    pub defaults_asked: BTreeSet<String>,
    /// Counts the gaps in the daemon's events. A default asked for in an
    /// earlier round may predate a change made meanwhile, and is not used.
    pub defaults_round: u64,
    pub edit: Option<Edit>,
    pub drag: Option<Drag>,
    pub saving: Saving,
    /// The last thing a layout command did, for the status line.
    pub status: Option<String>,
    /// The panel last brought on show by its tab, a shortcut or a step to
    /// the next one: where "next panel" steps from.
    pub current: Option<PanelId>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            presets: presets::builtins(),
            catalog: Catalog::default(),
            retry: Deadline::default(),
            misses: 0,
            told: None,
            defaults: BTreeMap::new(),
            defaults_asked: BTreeSet::new(),
            defaults_round: 0,
            edit: None,
            drag: None,
            saving: Saving::default(),
            status: None,
            current: None,
        }
    }
}

impl State {
    #[must_use]
    pub fn preset(&self, id: &LayoutPresetId) -> Option<&Preset> {
        self.presets.iter().find(|preset| preset.id == *id)
    }

    pub(super) fn preset_mut(&mut self, id: &LayoutPresetId) -> Option<&mut Preset> {
        self.presets.iter_mut().find(|preset| preset.id == *id)
    }

    #[must_use]
    pub const fn editing(&self) -> bool {
        self.edit.is_some()
    }
}

/// The workspace on show, from the inventory. `None` until the inventory
/// has it.
#[must_use]
pub fn workspace(app: &AppState) -> Option<&WorkspaceFacts> {
    app.inventory.workspace(app.nav.workspace()?)
}

/// The default preset of the repository the workspace on show belongs to.
#[must_use]
pub fn repository_default(app: &AppState) -> Option<&LayoutPresetId> {
    let repository = &workspace(app)?.repository;
    app.screens
        .workspace
        .workbench
        .defaults
        .get(repository)?
        .as_ref()
}

/// The preset the workspace on show is drawn in: the one it was last shown
/// in on this device, else its repository's default, else Code. A choice
/// naming a preset that is gone falls through to the next.
#[must_use]
pub fn active(app: &AppState) -> &Preset {
    active_for(app, workspace(app))
}

/// Whether `panel` can be seen in the workspace on show: its tab is the one
/// chosen, in a group that is not folded.
#[must_use]
pub fn is_showing(app: &AppState, panel: PanelId) -> bool {
    let layout = &active(app).layout;
    layout
        .leaf_of(panel)
        .is_some_and(|leaf| !leaf.collapsed && leaf.active_panel() == Some(panel))
}

/// The preset `workspace` is drawn in, whichever pane it is in.
#[must_use]
pub fn active_for<'a>(app: &'a AppState, workspace: Option<&WorkspaceFacts>) -> &'a Preset {
    let state = &app.screens.workspace.workbench;
    let default = workspace
        .and_then(|facts| state.defaults.get(&facts.repository))
        .and_then(Option::as_ref);
    let remembered = workspace.and_then(|facts| {
        app.prefs
            .view(&app.daemon.identity())
            .layout_presets
            .get(&facts.id)
    });
    remembered
        .and_then(|id| state.preset(id))
        .or_else(|| default.and_then(|id| state.preset(id)))
        .or_else(|| state.presets.first())
        .unwrap_or(&FALLBACK)
}

/// Never shown: `State::presets` always starts with the built-ins. It gives
/// [`active`] something to return instead of a panic if that ever breaks.
static FALLBACK: std::sync::LazyLock<Preset> = std::sync::LazyLock::new(|| Preset {
    id: LayoutPresetId(presets::CODE.to_owned()),
    name: crate::strings::workbench::PRESET_CODE.to_owned(),
    builtin: true,
    layout: presets::code_layout(),
});
