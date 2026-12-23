use std::collections::BTreeMap;

use archductor_core::archcar::protocol::WorkspaceChangeScope;
use rune_kit::SelectState;

use super::super::Fetch;
use crate::domain::changes::ChangedFile;
use crate::domain::commits::Commit;

/// One workspace's Changes panel.
#[derive(Debug, Default)]
pub struct Panel {
    /// Which changes are listed. Starts on all changes, and is remembered
    /// for as long as the app runs.
    pub scope: WorkspaceChangeScope,
    pub files: Fetch<Vec<ChangedFile>>,
    /// Recent commits on the branch, newest first, for the scope picker.
    pub commits: Vec<Commit>,
    /// Whether the scope picker is open.
    pub picker: SelectState,
}

#[derive(Default)]
pub struct State {
    panels: BTreeMap<String, Panel>,
    /// What a workspace nobody has opened yet shows.
    blank: Panel,
}

impl State {
    #[must_use]
    pub fn panel(&self, workspace: &str) -> &Panel {
        self.panels.get(workspace).unwrap_or(&self.blank)
    }

    pub(super) fn panel_mut(&mut self, workspace: &str) -> &mut Panel {
        self.panels.entry(workspace.to_owned()).or_default()
    }

    pub(super) fn opened(&self, workspace: &str) -> bool {
        self.panels.contains_key(workspace)
    }

    pub(in crate::screens::workspace) fn rename(&mut self, from: &str, to: &str) {
        if let Some(panel) = self.panels.remove(from) {
            self.panels.insert(to.to_owned(), panel);
        }
    }

    /// How many files the panel lists for the scope it is on, once it knows.
    /// The Changes tab's badge shows this while the panel is open, so the
    /// badge and the list always agree.
    #[must_use]
    pub fn listed_count(&self, workspace: &str) -> Option<usize> {
        self.panels.get(workspace)?.files.ready().map(Vec::len)
    }
}
