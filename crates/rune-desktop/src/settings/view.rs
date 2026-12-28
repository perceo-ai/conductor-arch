//! What this device remembers about one daemon: which workspaces are pinned,
//! which are on screen, and where each one was left.
//!
//! Everything here is keyed by the daemon's ids, so it follows a workspace
//! through a rename, and it is held per [`DaemonId`], so two daemons that
//! each have a workspace 7 do not share a pin.
//!
//! An id is only as good as the thing behind it. The daemon may hand a
//! deleted workspace's id to the next one it creates, and a saved connection
//! may be pointed at another computer. `reconcile` checks both against every
//! current inventory read; see [`Sighting`].

mod arrange;
mod reconcile;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::daemon::DaemonId;
use crate::domain::{ChatId, LayoutPresetId, WorkspaceId};

pub use arrange::{Section, SectionId};
use reconcile::Known;
pub use reconcile::Sighting;

/// Which way a second workspace pane opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    #[default]
    Right,
    Down,
}

/// One run of an unsent message, as it is written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DraftRun {
    Text {
        text: String,
    },
    /// A file, by its path in the workspace.
    File {
        path: String,
    },
    /// A command or skill, by name.
    Command {
        name: String,
    },
    /// Something said earlier in the chat.
    Quote {
        text: String,
    },
    /// The pull request of a workspace.
    PullRequest {
        number: i64,
        url: String,
    },
    /// Something a newer build can put in a message and this one cannot.
    #[serde(other)]
    Unknown,
}

/// Where a chat was being read when it was left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// The workspace the chat is in; none for an Archductor's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceId>,
    /// The row at the top of the view.
    pub row: String,
    /// How far below the top of the view the row starts, in whole points.
    /// Negative when it starts above it.
    pub offset: i32,
}

/// The workspaces on screen, in pane order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneLayout {
    pub workspaces: Vec<WorkspaceId>,
    /// Index into `workspaces` of the pane with focus.
    pub focused: usize,
    pub direction: SplitDirection,
}

impl PaneLayout {
    /// The most panes there ever are. A third would leave each too narrow
    /// to work in.
    pub const MAX: usize = 2;

    const fn new() -> Self {
        Self {
            workspaces: Vec::new(),
            focused: 0,
            direction: SplitDirection::Right,
        }
    }

    /// Keep only the panes `keep` accepts, each workspace once and no more
    /// than [`Self::MAX`], and keep focus on the pane that had it when that
    /// pane survives. A file written by hand or by another build may hold
    /// more.
    pub fn retain(&mut self, mut keep: impl FnMut(WorkspaceId) -> bool) {
        let focused = self.workspaces.get(self.focused).copied();
        let mut seen = BTreeSet::new();
        self.workspaces.retain(|workspace| {
            seen.len() < Self::MAX && keep(*workspace) && seen.insert(*workspace)
        });
        let last = self.workspaces.len().saturating_sub(1);
        self.focused = focused
            .and_then(|focused| self.workspaces.iter().position(|kept| *kept == focused))
            .unwrap_or_else(|| self.focused.min(last));
    }
}

/// What is remembered about one daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonView {
    /// Workspaces kept at the top of their repository in the sidebar.
    pub pinned_workspaces: BTreeSet<WorkspaceId>,
    /// Sections of the person's own, from top to bottom.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
    /// The section a workspace is filed in, in place of its repository.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    filed: BTreeMap<WorkspaceId, SectionId>,
    /// The order the person dragged rows into, group after group.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    order: Vec<WorkspaceId>,
    /// Sidebar sections the person folded shut, by the sidebar's section key.
    pub collapsed_sections: BTreeSet<String>,
    /// The layout preset each workspace was last shown in.
    pub layout_presets: BTreeMap<WorkspaceId, LayoutPresetId>,
    /// The chat each workspace was last showing.
    pub last_chats: BTreeMap<WorkspaceId, ChatId>,
    pub panes: PaneLayout,
    /// The unsent message of each chat that has one.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    drafts: BTreeMap<WorkspaceId, BTreeMap<ChatId, Vec<DraftRun>>>,
    /// The same for the chats of Archductors, which live in no workspace the
    /// daemon lists.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    archductor_drafts: BTreeMap<ChatId, Vec<DraftRun>>,
    /// Where each chat that was not left at its end was being read.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub places: BTreeMap<ChatId, Place>,
    /// The daemon's own id for itself when this was remembered, to tell when
    /// the same connection starts answering from another daemon.
    #[serde(skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
    /// What each remembered workspace id meant, to tell a reused id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    known: BTreeMap<WorkspaceId, Known>,
}

impl DaemonView {
    /// The daemon's own id for itself when this was last checked against
    /// it. `None` when nothing has been checked, or the daemon never said.
    #[must_use]
    pub fn instance(&self) -> Option<&str> {
        self.instance.as_deref()
    }

    const fn new() -> Self {
        Self {
            pinned_workspaces: BTreeSet::new(),
            sections: Vec::new(),
            filed: BTreeMap::new(),
            order: Vec::new(),
            collapsed_sections: BTreeSet::new(),
            layout_presets: BTreeMap::new(),
            last_chats: BTreeMap::new(),
            panes: PaneLayout::new(),
            drafts: BTreeMap::new(),
            archductor_drafts: BTreeMap::new(),
            places: BTreeMap::new(),
            instance: None,
            known: BTreeMap::new(),
        }
    }

    /// Pin `workspace`, or unpin it when it is pinned.
    pub fn toggle_pin(&mut self, workspace: WorkspaceId) {
        if !self.pinned_workspaces.remove(&workspace) {
            self.pinned_workspaces.insert(workspace);
        }
    }

    /// Fold the sidebar section `key` shut, or open it when it is shut.
    pub fn toggle_section(&mut self, key: String) {
        if !self.collapsed_sections.remove(&key) {
            self.collapsed_sections.insert(key);
        }
    }

    /// The unsent message of `chat`, which is in the workspace `home`, or is
    /// an Archductor's when that is `None`.
    #[must_use]
    pub fn draft(&self, home: Option<WorkspaceId>, chat: ChatId) -> Option<&[DraftRun]> {
        let drafts = match home {
            Some(workspace) => self.drafts.get(&workspace)?,
            None => &self.archductor_drafts,
        };
        drafts.get(&chat).map(Vec::as_slice)
    }

    /// The chats of `workspace` that have an unsent message.
    pub fn drafts_in(&self, workspace: WorkspaceId) -> impl Iterator<Item = ChatId> {
        let drafts = self.drafts.get(&workspace);
        drafts.into_iter().flat_map(|drafts| drafts.keys().copied())
    }

    /// Whether there is nothing here worth writing down.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pinned_workspaces.is_empty()
            && self.sections.is_empty()
            && self.order.is_empty()
            && self.collapsed_sections.is_empty()
            && self.layout_presets.is_empty()
            && self.last_chats.is_empty()
            && self.panes == PaneLayout::new()
            && self.drafts.is_empty()
            && self.archductor_drafts.is_empty()
            && self.places.is_empty()
    }

    /// Every workspace something is remembered about.
    fn remembered(&self) -> BTreeSet<WorkspaceId> {
        let pins = self.pinned_workspaces.iter();
        let presets = self.layout_presets.keys();
        let chats = self.last_chats.keys();
        let panes = self.panes.workspaces.iter();
        let drafts = self.drafts.keys();
        let places = self
            .places
            .values()
            .filter_map(|place| place.workspace.as_ref());
        pins.chain(presets)
            .chain(chats)
            .chain(panes)
            .chain(drafts)
            .chain(self.filed.keys())
            .chain(&self.order)
            .chain(places)
            .copied()
            .collect()
    }

    /// Drop everything remembered about `workspace`.
    fn forget_workspace(&mut self, workspace: WorkspaceId) {
        self.pinned_workspaces.remove(&workspace);
        self.filed.remove(&workspace);
        self.order.retain(|placed| *placed != workspace);
        self.layout_presets.remove(&workspace);
        self.last_chats.remove(&workspace);
        self.panes.retain(|pane| pane != workspace);
        self.drafts.remove(&workspace);
        self.places
            .retain(|_, place| place.workspace != Some(workspace));
        self.known.remove(&workspace);
    }
}

/// One [`DaemonView`] per daemon the app has been pointed at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DaemonViews {
    views: BTreeMap<DaemonId, DaemonView>,
}

/// What a daemon nobody has touched yet looks like.
static UNTOUCHED: DaemonView = DaemonView::new();

impl DaemonViews {
    /// What is remembered about `daemon`. Never fails: a daemon seen for the
    /// first time has an empty view.
    #[must_use]
    pub fn of(&self, daemon: &DaemonId) -> &DaemonView {
        self.views.get(daemon).unwrap_or(&UNTOUCHED)
    }

    /// The view of `daemon`, to change it.
    pub fn of_mut(&mut self, daemon: &DaemonId) -> &mut DaemonView {
        self.views.entry(daemon.clone()).or_default()
    }

    /// Keep `runs` as the unsent message of `chat`, or forget it when there
    /// is none. See [`DaemonView::draft`] for `home`.
    pub fn keep_draft(
        &mut self,
        daemon: &DaemonId,
        home: Option<WorkspaceId>,
        chat: ChatId,
        runs: Vec<DraftRun>,
    ) {
        if !runs.is_empty() {
            let view = self.of_mut(daemon);
            let drafts = match home {
                Some(workspace) => view.drafts.entry(workspace).or_default(),
                None => &mut view.archductor_drafts,
            };
            drafts.insert(chat, runs);
            return;
        }
        let Some(view) = self.views.get_mut(daemon) else {
            return;
        };
        let Some(workspace) = home else {
            view.archductor_drafts.remove(&chat);
            return;
        };
        if let Some(drafts) = view.drafts.get_mut(&workspace) {
            drafts.remove(&chat);
            if drafts.is_empty() {
                view.drafts.remove(&workspace);
            }
        }
    }

    /// Forget what is remembered about a daemon, such as a saved connection
    /// that was removed.
    pub fn forget(&mut self, daemon: &DaemonId) -> bool {
        self.views.remove(daemon).is_some()
    }

    /// Note which workspace each id remembered about `daemon` stands for,
    /// where that is not noted yet. `folder_of` gives a listed workspace's
    /// folder. Call it before saving.
    pub fn learn<'a>(
        &mut self,
        daemon: &DaemonId,
        folder_of: impl Fn(WorkspaceId) -> Option<&'a str>,
    ) {
        if let Some(view) = self.views.get_mut(daemon) {
            view.learn(folder_of);
        }
    }

    /// Check what is remembered about `daemon` against what it just said.
    /// Returns whether anything changed. Does not start remembering a daemon
    /// nothing is remembered about. See [`Sighting`].
    pub fn reconcile(&mut self, daemon: &DaemonId, seen: &Sighting) -> bool {
        self.views
            .get_mut(daemon)
            .is_some_and(|view| view.reconcile(seen))
    }

    pub(super) fn tidy(&mut self) {
        for view in self.views.values_mut() {
            view.panes.retain(|_| true);
        }
    }
}

/// One element of the list a [`DaemonViews`] is written as. JSON object keys
/// are strings, and a daemon's identity is not one, so the file holds a list
/// of views that each name their daemon.
///
/// The view is nested, not flattened into the element: serde reads a
/// flattened struct through a buffer that cannot turn the text key `"12"`
/// back into a workspace id.
#[derive(Serialize)]
struct Written<'a> {
    daemon: &'a DaemonId,
    view: &'a DaemonView,
}

#[derive(Deserialize)]
struct Read {
    daemon: DaemonId,
    #[serde(default)]
    view: DaemonView,
}

impl Serialize for DaemonViews {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            self.views
                .iter()
                .filter(|(_, view)| !view.is_empty())
                .map(|(daemon, view)| Written { daemon, view }),
        )
    }
}

impl<'de> Deserialize<'de> for DaemonViews {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let views = Vec::<Read>::deserialize(deserializer)?
            .into_iter()
            .map(|read| (read.daemon, read.view))
            .collect();
        Ok(Self { views })
    }
}
