use std::collections::BTreeMap;

use archductor_core::archcar::protocol::WorkspaceChangeScope;

use super::super::Fetch;
use crate::ui::diff::DiffPane;

/// What the viewer is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// One file's changes within a scope.
    File {
        path: String,
        scope: WorkspaceChangeScope,
    },
    /// Everything one commit changed, with its message.
    Commit { sha: String },
}

/// One workspace's diff viewer.
#[derive(Default)]
pub struct Viewer {
    pub target: Option<Target>,
    /// Whether the diff for `target` has arrived; the diff itself is in
    /// `pane`.
    pub load: Fetch<()>,
    pub pane: DiffPane,
    /// How many diffs this viewer has been asked to show. The view gives
    /// each one its own place in the tree, so rows drawn for one diff are
    /// never taken for another's.
    pub shown: u64,
    /// Counts the reads of `target`'s diff. Only the latest one's answer is
    /// taken: an earlier one for the same target can land after it.
    pub reads: u64,
    /// Leave out changes that are only in spaces.
    pub ignore_whitespace: bool,
    /// A line of the open file to scroll to once its diff is here.
    pub(super) reveal: Option<u32>,
}

impl Viewer {
    /// The file on show and the scope it was opened in, if it is a file.
    #[must_use]
    pub fn open_file(&self) -> Option<(&str, &WorkspaceChangeScope)> {
        match &self.target {
            Some(Target::File { path, scope }) => Some((path, scope)),
            Some(Target::Commit { .. }) | None => None,
        }
    }
}

#[derive(Default)]
pub struct State {
    viewers: BTreeMap<String, Viewer>,
    /// What a workspace with nothing opened shows.
    blank: Viewer,
    /// The diffs drawn in the last frame; see `put_away`.
    pub(super) on_screen: Vec<(String, u64)>,
}

impl State {
    #[must_use]
    pub fn viewer(&self, workspace: &str) -> &Viewer {
        self.viewers.get(workspace).unwrap_or(&self.blank)
    }

    pub(in crate::screens::workspace) fn viewer_mut(&mut self, workspace: &str) -> &mut Viewer {
        self.viewers.entry(workspace.to_owned()).or_default()
    }

    pub(in crate::screens::workspace) fn rename(&mut self, from: &str, to: &str) {
        if let Some(viewer) = self.viewers.remove(from) {
            self.viewers.insert(to.to_owned(), viewer);
        }
    }
}
