//! What is picked in the watch picker, and the rules for changing it.
//!
//! A workspace covers all its chats, so picking one drops any of its chats
//! picked singly, and a chat cannot be toggled while its workspace is
//! picked. Unpicking the workspace does not bring those chats back.

use std::collections::{BTreeMap, BTreeSet};

use archductor_core::archductors::{ArchductorTarget, ArchductorTargetSpec};

/// How a workspace's row is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceCheck {
    Off,
    /// This many of its chats are picked singly.
    Some(usize),
    /// The whole workspace.
    All,
}

/// How a chat's row is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatCheck {
    Off,
    On,
    /// Its workspace is picked, which covers it. It cannot be toggled.
    Covered,
}

/// The picked workspaces, by name, and chats, by id with their workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    workspaces: BTreeSet<String>,
    chats: BTreeMap<i64, String>,
}

impl Selection {
    /// What an Archductor watches now. A chat whose workspace is also
    /// watched is already covered and is left out.
    #[must_use]
    pub fn from_targets(targets: &[ArchductorTarget]) -> Self {
        let workspaces: BTreeSet<String> = targets
            .iter()
            .filter_map(|target| match target {
                ArchductorTarget::Workspace { workspace } => Some(workspace.clone()),
                ArchductorTarget::Chat { .. } => None,
            })
            .collect();
        let chats = targets
            .iter()
            .filter_map(|target| match target {
                ArchductorTarget::Chat {
                    workspace,
                    thread_id,
                    ..
                } if !workspaces.contains(workspace) => Some((*thread_id, workspace.clone())),
                _ => None,
            })
            .collect();
        Self { workspaces, chats }
    }

    pub fn toggle_workspace(&mut self, workspace: &str) {
        if self.workspaces.remove(workspace) {
            return;
        }
        self.chats.retain(|_, owner| owner != workspace);
        self.workspaces.insert(workspace.to_owned());
    }

    /// Does nothing while the chat's workspace is picked.
    pub fn toggle_chat(&mut self, workspace: &str, thread_id: i64) {
        if self.workspaces.contains(workspace) {
            return;
        }
        if self.chats.remove(&thread_id).is_none() {
            self.chats.insert(thread_id, workspace.to_owned());
        }
    }

    #[must_use]
    pub fn workspace(&self, workspace: &str) -> WorkspaceCheck {
        if self.workspaces.contains(workspace) {
            return WorkspaceCheck::All;
        }
        match self.chats.values().filter(|owner| *owner == workspace).count() {
            0 => WorkspaceCheck::Off,
            picked => WorkspaceCheck::Some(picked),
        }
    }

    #[must_use]
    pub fn chat(&self, workspace: &str, thread_id: i64) -> ChatCheck {
        if self.workspaces.contains(workspace) {
            ChatCheck::Covered
        } else if self.chats.contains_key(&thread_id) {
            ChatCheck::On
        } else {
            ChatCheck::Off
        }
    }

    /// How many workspaces and how many single chats are picked.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        (self.workspaces.len(), self.chats.len())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.workspaces.is_empty() && self.chats.is_empty()
    }

    pub fn workspaces(&self) -> impl Iterator<Item = &str> {
        self.workspaces.iter().map(String::as_str)
    }

    /// Each picked chat's id and workspace.
    pub fn chats(&self) -> impl Iterator<Item = (i64, &str)> {
        self.chats.iter().map(|(id, owner)| (*id, owner.as_str()))
    }

    /// What to send the daemon: workspaces, then chats.
    #[must_use]
    pub fn specs(&self) -> Vec<ArchductorTargetSpec> {
        let workspaces = self
            .workspaces
            .iter()
            .map(|workspace| ArchductorTargetSpec::Workspace {
                workspace: workspace.clone(),
            });
        let chats = self
            .chats
            .keys()
            .map(|thread_id| ArchductorTargetSpec::Chat {
                thread_id: *thread_id,
            });
        workspaces.chain(chats).collect()
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::archductors::{ArchductorTarget, ArchductorTargetSpec};

    use super::{ChatCheck, Selection, WorkspaceCheck};

    fn chat(workspace: &str, thread_id: i64) -> ArchductorTarget {
        ArchductorTarget::Chat {
            workspace: workspace.to_owned(),
            thread_id,
            title: None,
        }
    }

    fn workspace(name: &str) -> ArchductorTarget {
        ArchductorTarget::Workspace {
            workspace: name.to_owned(),
        }
    }

    #[test]
    fn a_watched_workspace_absorbs_its_chats() {
        let selection = Selection::from_targets(&[
            chat("payments", 4),
            workspace("payments"),
            workspace("payments"),
            chat("logs", 9),
        ]);
        assert_eq!(selection.counts(), (1, 1));
        assert_eq!(selection.chat("payments", 4), ChatCheck::Covered);
        assert_eq!(selection.chat("logs", 9), ChatCheck::On);
        assert_eq!(selection.workspace("logs"), WorkspaceCheck::Some(1));
    }

    #[test]
    fn picking_a_workspace_drops_its_single_chats_for_good() {
        let mut selection = Selection::default();
        selection.toggle_chat("payments", 4);
        selection.toggle_chat("payments", 5);
        assert_eq!(selection.workspace("payments"), WorkspaceCheck::Some(2));

        selection.toggle_workspace("payments");
        assert_eq!(selection.workspace("payments"), WorkspaceCheck::All);
        assert_eq!(selection.counts(), (1, 0));

        selection.toggle_workspace("payments");
        assert_eq!(selection.workspace("payments"), WorkspaceCheck::Off);
        assert_eq!(selection.chat("payments", 4), ChatCheck::Off);
    }

    #[test]
    fn a_covered_chat_cannot_be_toggled() {
        let mut selection = Selection::default();
        selection.toggle_workspace("payments");
        selection.toggle_chat("payments", 4);
        assert_eq!(selection.chat("payments", 4), ChatCheck::Covered);
        assert_eq!(selection.counts(), (1, 0));
    }

    #[test]
    fn the_wire_form_lists_workspaces_then_chats() {
        let mut selection = Selection::default();
        selection.toggle_chat("logs", 9);
        selection.toggle_workspace("payments");
        assert_eq!(
            selection.specs(),
            vec![
                ArchductorTargetSpec::Workspace {
                    workspace: "payments".to_owned()
                },
                ArchductorTargetSpec::Chat { thread_id: 9 },
            ]
        );
        assert!(Selection::default().specs().is_empty());
    }
}
