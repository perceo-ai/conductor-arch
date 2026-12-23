//! Checking what is remembered against what the daemon says now.
//!
//! Two things can make a remembered id mean something else:
//!
//! - **The workspace id was reused.** The daemon numbers workspaces from the
//!   highest id in use, so deleting the newest workspace and creating another
//!   gives the new one the old one's id. A workspace's folder never changes
//!   while it lives (a rename leaves it where it is), so the folder each id
//!   had is kept beside it. The same id with another folder is another
//!   workspace, and what was remembered about the old one is dropped.
//! - **The daemon was replaced.** A saved connection can be removed and
//!   another computer saved under the same id, and a daemon's data can be
//!   wiped. Either way every id starts over. The daemon's own id for itself
//!   is kept with the view; when it changes, the view is for a daemon that
//!   is gone and is cleared.
//!
//! A workspace the daemon does not list is not forgotten at once. The daemon
//! hides a workspace while deleting it and brings it back if the delete
//! fails, and a pin must survive that. It is forgotten once it has stayed
//! away for [`FORGET_AFTER_SECS`], which only keeps the file from growing:
//! the folder check already covers a reused id.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::DaemonView;
use crate::domain::WorkspaceId;

/// How long a workspace may be missing before it is forgotten: 30 days.
const FORGET_AFTER_SECS: u64 = 30 * 24 * 60 * 60;

/// What a remembered workspace id meant when it was last seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Known {
    /// The folder its worktree is in. Fixed for the workspace's life.
    path: String,
    /// When the daemon first stopped listing it, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    missing_since: Option<u64>,
}

/// What one current inventory read says about a daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sighting {
    /// The daemon's own id for itself, when it reports one.
    pub instance: Option<String>,
    /// Every workspace it lists, with the folder its worktree is in.
    pub workspaces: BTreeMap<WorkspaceId, String>,
    /// When the read was made, in seconds since 1970.
    pub at: u64,
}

impl Sighting {
    /// A sighting made now.
    #[must_use]
    pub fn now(instance: Option<String>, workspaces: BTreeMap<WorkspaceId, String>) -> Self {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Self {
            instance,
            workspaces,
            at,
        }
    }
}

impl DaemonView {
    /// Note the folder of every remembered workspace that has none noted
    /// yet, asking `folder_of` for it. Call it when something is remembered,
    /// so a workspace deleted a moment later is still known by its folder.
    pub(super) fn learn<'a>(&mut self, folder_of: impl Fn(WorkspaceId) -> Option<&'a str>) {
        for workspace in self.remembered() {
            if self.known.contains_key(&workspace) {
                continue;
            }
            if let Some(path) = folder_of(workspace) {
                let known = Known {
                    path: path.to_owned(),
                    missing_since: None,
                };
                self.known.insert(workspace, known);
            }
        }
    }

    /// Bring this view in line with `seen`. Returns whether it changed.
    pub(super) fn reconcile(&mut self, seen: &Sighting) -> bool {
        let before = self.clone();
        self.follow_instance(seen.instance.as_deref());
        for workspace in self.remembered() {
            self.check_workspace(workspace, seen);
        }
        let remembered = self.remembered();
        self.known.retain(|id, _| remembered.contains(id));
        *self != before
    }

    fn follow_instance(&mut self, theirs: Option<&str>) {
        // A daemon too old to report its id says nothing either way.
        let Some(theirs) = theirs else {
            return;
        };
        if self.instance.as_deref().is_some_and(|ours| ours != theirs) {
            *self = Self::new();
        }
        self.instance = Some(theirs.to_owned());
    }

    fn check_workspace(&mut self, workspace: WorkspaceId, seen: &Sighting) {
        let listed = seen.workspaces.get(&workspace);
        let gone = match (listed, self.known.get_mut(&workspace)) {
            (Some(path), Some(known)) => {
                known.missing_since = None;
                known.path != *path
            }
            (Some(path), None) => {
                let known = Known {
                    path: path.clone(),
                    missing_since: None,
                };
                self.known.insert(workspace, known);
                false
            }
            (None, Some(known)) => {
                let since = *known.missing_since.get_or_insert(seen.at);
                seen.at.saturating_sub(since) >= FORGET_AFTER_SECS
            }
            // Never seen alive, and not there now: nothing to wait for.
            (None, None) => true,
        };
        if gone {
            self.forget_workspace(workspace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FORGET_AFTER_SECS, Sighting};
    use crate::domain::{ChatId, LayoutPresetId, WorkspaceId};
    use crate::settings::DaemonView;

    const TOKYO: WorkspaceId = WorkspaceId(7);

    fn seen(instance: &str, workspaces: &[(i64, &str)], at: u64) -> Sighting {
        Sighting {
            instance: Some(instance.to_owned()),
            workspaces: workspaces
                .iter()
                .map(|(id, path)| (WorkspaceId(*id), (*path).to_owned()))
                .collect(),
            at,
        }
    }

    /// A view that remembers a pin, a layout and a chat for workspace 7, as
    /// last seen in `/w/tokyo` on daemon `a`.
    fn remembering_tokyo() -> DaemonView {
        let mut view = DaemonView::default();
        view.toggle_pin(TOKYO);
        view.layout_presets
            .insert(TOKYO, LayoutPresetId("review".into()));
        view.last_chats.insert(TOKYO, ChatId(41));
        view.panes.workspaces.push(TOKYO);
        view.toggle_section("archductors".into());
        assert!(view.reconcile(&seen("a", &[(7, "/w/tokyo")], 100)));
        view
    }

    fn forgot_tokyo(view: &DaemonView) -> bool {
        !view.pinned_workspaces.contains(&TOKYO)
            && view.layout_presets.is_empty()
            && view.last_chats.is_empty()
            && view.panes.workspaces.is_empty()
    }

    #[test]
    fn nothing_changes_while_the_daemon_says_the_same() {
        let mut view = remembering_tokyo();
        let before = view.clone();
        assert!(!view.reconcile(&seen("a", &[(7, "/w/tokyo"), (8, "/w/oslo")], 200)));
        assert_eq!(view, before);
    }

    #[test]
    fn a_rename_changes_nothing_because_the_folder_stays() {
        // The daemon renames the row; id and folder are what they were.
        let mut view = remembering_tokyo();
        assert!(!view.reconcile(&seen("a", &[(7, "/w/tokyo")], 200)));
        assert!(view.pinned_workspaces.contains(&TOKYO));
    }

    #[test]
    fn an_id_given_to_another_workspace_does_not_inherit() {
        let mut view = remembering_tokyo();
        assert!(view.reconcile(&seen("a", &[(7, "/w/lisbon")], 200)));
        assert!(forgot_tokyo(&view));
        assert!(
            view.collapsed_sections.contains("archductors"),
            "what is not about that workspace stays"
        );

        // Lisbon is its own workspace from here on.
        view.toggle_pin(TOKYO);
        view.reconcile(&seen("a", &[(7, "/w/lisbon")], 300));
        assert!(!view.reconcile(&seen("a", &[(7, "/w/lisbon")], 400)));
        assert!(view.pinned_workspaces.contains(&TOKYO));
    }

    #[test]
    fn a_workspace_that_comes_back_was_never_forgotten() {
        // A delete that fails: hidden for a while, then listed again.
        let mut view = remembering_tokyo();
        assert!(view.reconcile(&seen("a", &[], 200)), "the absence is noted");
        assert!(view.pinned_workspaces.contains(&TOKYO));
        assert!(view.reconcile(&seen("a", &[(7, "/w/tokyo")], 260)));
        assert_eq!(view, remembering_tokyo());
    }

    #[test]
    fn a_workspace_gone_for_a_long_time_is_forgotten() {
        let mut view = remembering_tokyo();
        view.reconcile(&seen("a", &[], 200));
        view.reconcile(&seen("a", &[], 200 + FORGET_AFTER_SECS - 1));
        assert!(view.pinned_workspaces.contains(&TOKYO));
        assert!(view.reconcile(&seen("a", &[], 200 + FORGET_AFTER_SECS)));
        assert!(forgot_tokyo(&view));
    }

    #[test]
    fn something_remembered_about_a_workspace_never_seen_is_dropped() {
        let mut view = DaemonView::default();
        view.last_chats.insert(WorkspaceId(99), ChatId(1));
        assert!(view.reconcile(&seen("a", &[(7, "/w/tokyo")], 100)));
        assert!(view.is_empty());
    }

    #[test]
    fn another_daemon_behind_the_same_connection_starts_clean() {
        let mut view = remembering_tokyo();
        // Same workspace id, same folder even: still another daemon.
        assert!(view.reconcile(&seen("b", &[(7, "/w/tokyo")], 200)));
        assert!(view.is_empty());

        view.toggle_pin(TOKYO);
        view.reconcile(&seen("b", &[(7, "/w/tokyo")], 300));
        assert!(!view.reconcile(&seen("b", &[(7, "/w/tokyo")], 400)));
        assert!(view.pinned_workspaces.contains(&TOKYO));
    }

    #[test]
    fn a_daemon_that_does_not_say_who_it_is_is_taken_at_its_word() {
        let mut view = remembering_tokyo();
        let silent = Sighting {
            instance: None,
            ..seen("a", &[(7, "/w/tokyo")], 200)
        };
        assert!(!view.reconcile(&silent));
        assert!(view.pinned_workspaces.contains(&TOKYO));
    }

    #[test]
    fn what_each_id_meant_is_written_and_read_back() {
        let mut view = remembering_tokyo();
        view.reconcile(&seen("a", &[], 200));
        let written = serde_json::to_string(&view).unwrap();
        assert!(written.contains(r#""instance":"a""#), "{written}");
        assert!(
            written.contains(r#""known":{"7":{"path":"/w/tokyo","missing_since":200}}"#),
            "{written}"
        );
        assert_eq!(serde_json::from_str::<DaemonView>(&written).unwrap(), view);
    }
}
