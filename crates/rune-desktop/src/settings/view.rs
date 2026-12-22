//! What this device remembers about one daemon: which workspaces are pinned,
//! which are on screen, and where each one was left.
//!
//! Everything here is keyed by the daemon's ids, so it follows a workspace
//! through a rename, and it is held per [`DaemonId`], so two daemons that
//! each have a workspace 7 do not share a pin.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::daemon::DaemonId;
use crate::domain::{ChatId, LayoutPresetId, WorkspaceId};

/// Which way a second workspace pane opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    #[default]
    Right,
    Down,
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
    const fn new() -> Self {
        Self {
            workspaces: Vec::new(),
            focused: 0,
            direction: SplitDirection::Right,
        }
    }

    /// Keep only the panes `keep` accepts, each workspace once, and keep
    /// focus on the pane that had it when that pane survives.
    pub fn retain(&mut self, mut keep: impl FnMut(WorkspaceId) -> bool) {
        let focused = self.workspaces.get(self.focused).copied();
        let mut seen = BTreeSet::new();
        self.workspaces
            .retain(|workspace| keep(*workspace) && seen.insert(*workspace));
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
    /// Sidebar sections the person folded shut, by the sidebar's section key.
    pub collapsed_sections: BTreeSet<String>,
    /// The layout preset each workspace was last shown in.
    pub layout_presets: BTreeMap<WorkspaceId, LayoutPresetId>,
    /// The chat each workspace was last showing.
    pub last_chats: BTreeMap<WorkspaceId, ChatId>,
    pub panes: PaneLayout,
}

impl DaemonView {
    const fn new() -> Self {
        Self {
            pinned_workspaces: BTreeSet::new(),
            collapsed_sections: BTreeSet::new(),
            layout_presets: BTreeMap::new(),
            last_chats: BTreeMap::new(),
            panes: PaneLayout::new(),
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

    /// Whether there is nothing here worth writing down.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::new()
    }

    /// Forget every workspace that is not in `live`. Returns whether anything
    /// was forgotten.
    ///
    /// A deleted workspace must not leave its pin behind: the daemon may give
    /// its id to the next workspace it creates.
    pub fn retain_workspaces(&mut self, live: &BTreeSet<WorkspaceId>) -> bool {
        let before = self.clone();
        self.pinned_workspaces.retain(|id| live.contains(id));
        self.layout_presets.retain(|id, _| live.contains(id));
        self.last_chats.retain(|id, _| live.contains(id));
        self.panes.retain(|id| live.contains(&id));
        *self != before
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

    /// Forget what is remembered about a daemon, such as a saved connection
    /// that was removed.
    pub fn forget(&mut self, daemon: &DaemonId) -> bool {
        self.views.remove(daemon).is_some()
    }

    /// See [`DaemonView::retain_workspaces`]. Does not start remembering a
    /// daemon that had nothing to forget.
    pub fn retain_workspaces(&mut self, daemon: &DaemonId, live: &BTreeSet<WorkspaceId>) -> bool {
        self.views
            .get_mut(daemon)
            .is_some_and(|view| view.retain_workspaces(live))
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{DaemonView, DaemonViews, PaneLayout, SplitDirection};
    use crate::daemon::DaemonId;
    use crate::domain::{ChatId, LayoutPresetId, WorkspaceId};

    fn ids(ids: &[i64]) -> BTreeSet<WorkspaceId> {
        ids.iter().copied().map(WorkspaceId).collect()
    }

    fn busy_view() -> DaemonView {
        let mut view = DaemonView::default();
        view.toggle_pin(WorkspaceId(3));
        view.toggle_pin(WorkspaceId(7));
        view.layout_presets
            .insert(WorkspaceId(3), LayoutPresetId("review".into()));
        view.last_chats.insert(WorkspaceId(3), ChatId(41));
        view.last_chats.insert(WorkspaceId(8), ChatId(52));
        view.panes = PaneLayout {
            workspaces: vec![WorkspaceId(8), WorkspaceId(3)],
            focused: 1,
            direction: SplitDirection::Down,
        };
        view
    }

    #[test]
    fn two_daemons_do_not_share_a_pin() {
        let mut views = DaemonViews::default();
        let devbox = DaemonId::Saved("devbox".into());
        views.of_mut(&DaemonId::Local).toggle_pin(WorkspaceId(7));
        assert!(
            views
                .of(&DaemonId::Local)
                .pinned_workspaces
                .contains(&WorkspaceId(7))
        );
        assert!(views.of(&devbox).pinned_workspaces.is_empty());
        assert!(views.of(&DaemonId::EnvPinned("devbox".into())).is_empty());
    }

    #[test]
    fn a_deleted_workspace_is_forgotten_everywhere() {
        let mut view = busy_view();
        assert!(view.retain_workspaces(&ids(&[3, 7])));
        assert_eq!(view.pinned_workspaces, ids(&[3, 7]));
        assert_eq!(
            view.last_chats.keys().copied().collect::<BTreeSet<_>>(),
            ids(&[3])
        );
        assert_eq!(view.panes.workspaces, [WorkspaceId(3)]);
        assert_eq!(view.panes.focused, 0, "focus stays on the pane that had it");
        assert!(
            !view.retain_workspaces(&ids(&[3, 7])),
            "nothing left to forget"
        );
    }

    #[test]
    fn forgetting_does_not_start_remembering_a_daemon() {
        let mut views = DaemonViews::default();
        assert!(!views.retain_workspaces(&DaemonId::Local, &ids(&[])));
        assert_eq!(views, DaemonViews::default());
    }

    #[test]
    fn panes_hold_each_workspace_once_and_focus_stays_in_range() {
        let mut panes = PaneLayout {
            workspaces: vec![WorkspaceId(1), WorkspaceId(1), WorkspaceId(2)],
            focused: 9,
            direction: SplitDirection::Right,
        };
        panes.retain(|_| true);
        assert_eq!(panes.workspaces, [WorkspaceId(1), WorkspaceId(2)]);
        assert_eq!(panes.focused, 1);
        panes.retain(|_| false);
        assert_eq!(panes.focused, 0);
    }

    #[test]
    fn views_are_written_as_a_list_that_names_each_daemon() {
        let mut views = DaemonViews::default();
        *views.of_mut(&DaemonId::Saved("devbox".into())) = busy_view();
        views.of_mut(&DaemonId::Local);
        let written = serde_json::to_value(&views).unwrap();
        assert_eq!(
            written,
            serde_json::json!([{
                "daemon": { "kind": "saved", "id": "devbox" },
                "view": {
                    "pinned_workspaces": [3, 7],
                    "collapsed_sections": [],
                    "layout_presets": { "3": "review" },
                    "last_chats": { "3": 41, "8": 52 },
                    "panes": { "workspaces": [8, 3], "focused": 1, "direction": "down" },
                },
            }]),
            "a daemon with nothing remembered is not written"
        );
        let mut read: DaemonViews = serde_json::from_value(written).unwrap();
        assert_eq!(read.of(&DaemonId::Saved("devbox".into())), &busy_view());
        assert!(read.forget(&DaemonId::Saved("devbox".into())));
        assert_eq!(read, DaemonViews::default());
    }
}
