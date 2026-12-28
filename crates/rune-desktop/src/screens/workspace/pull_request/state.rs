//! What the pull request strip and the Checks panel keep, per workspace.

use std::collections::HashMap;

use archductor_core::archcar::protocol::ArchcarConfiguredCheck;
use archductor_core::check_failure::{ActionsJob, CheckFailure};
use archductor_core::github_actions::WorkflowRunSummary;

use crate::domain::pull_request::{Action, ChecksSummary, Readiness, Said};

/// Something read from the daemon on demand. What was read last stays on
/// screen while it is read again, and after a failed read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded<T> {
    pub value: Option<T>,
    pub loading: bool,
    /// Why the last read failed, in words for a person.
    pub problem: Option<String>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self {
            value: None,
            loading: false,
            problem: None,
        }
    }
}

impl<T> Loaded<T> {
    pub(super) fn start(&mut self) {
        self.loading = true;
        self.problem = None;
    }

    pub(super) fn finish(&mut self, outcome: Result<T, String>) {
        self.loading = false;
        match outcome {
            Ok(value) => self.value = Some(value),
            Err(problem) => self.problem = Some(problem),
        }
    }
}

/// A read repeated on a timer: whether one is out, and when the last one
/// came back, in seconds on the app's clock.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Repeating {
    pub in_flight: bool,
    /// Something changed while the read was out, so its answer is already
    /// old: read once more when it lands.
    pub stale: bool,
    pub answered_at: Option<f64>,
}

/// Which button put a request to the agent in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asking {
    /// The strip's action button.
    Strip(Action),
    /// The review button.
    Review,
    /// The button that goes on after a merge. It asks the service, but it
    /// holds the other two back just the same: the branch is changing.
    NewBranch,
    /// The service does the next step itself.
    Step,
    /// "Ship it" is started or stopped.
    Ship,
}

/// What the Checks panel shows beyond the summary. Read when the panel
/// comes on screen, not on a timer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Panel {
    pub readiness: Loaded<Readiness>,
    pub runs: Loaded<WorkflowRunSummary>,
    pub configured: Loaded<Vec<ArchcarConfiguredCheck>>,
    /// Why each job that is folded open did not pass.
    pub(super) explained: Vec<(ActionsJob, Loaded<CheckFailure>)>,
    /// Jobs the service was asked to run again and has not answered for.
    pub(super) rerunning: Vec<ActionsJob>,
}

impl Panel {
    pub(super) fn explained(&self, job: ActionsJob) -> Option<&Loaded<CheckFailure>> {
        let mut shown = self.explained.iter();
        shown.find(|(shown, _)| *shown == job).map(|(_, read)| read)
    }
}

/// One workspace's pull request state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    /// The one checks summary every surface reads: the strip, the Checks
    /// panel, and whatever else needs it. The last answer is kept through a
    /// re-read or a failure, so nothing blinks back to "unknown".
    pub summary: Option<ChecksSummary>,
    pub(super) summary_read: Repeating,
    pub(super) github_sync: Repeating,
    /// The pull request the last GitHub sync was for (`None` for a branch
    /// without one), so a new pull request is asked about at once instead
    /// of at the next tick. Means nothing before the first sync.
    pub(super) synced_for: Option<i64>,
    /// A request to the agent is on its way. One at a time: two would race
    /// to create the same chat.
    pub asking: Option<Asking>,
    pub panel: Panel,
    /// The next step towards the merge, and "Ship it".
    pub ship: Said,
    pub(super) step_read: Repeating,
}

/// Every workspace's entry, by workspace name. A switch of machine resets
/// the whole screen state, so names never cross machines here.
#[derive(Debug, Default)]
pub struct State {
    /// The app's clock at the last frame, to stamp answers with.
    pub(super) clock: f64,
    /// Whether the window had focus at the last frame.
    pub(super) window_focused: bool,
    entries: HashMap<String, Entry>,
}

impl State {
    #[must_use]
    pub fn entry(&self, workspace: &str) -> Option<&Entry> {
        self.entries.get(workspace)
    }

    pub(super) fn entry_mut(&mut self, workspace: &str) -> Option<&mut Entry> {
        self.entries.get_mut(workspace)
    }

    pub(super) fn ensure(&mut self, workspace: &str) -> &mut Entry {
        self.entries.entry(workspace.to_owned()).or_default()
    }

    /// Follow a rename, so the entry is not orphaned under the old name.
    pub(super) fn rename(&mut self, old_name: &str, new_name: &str) {
        if let Some(entry) = self.entries.remove(old_name) {
            self.entries.insert(new_name.to_owned(), entry);
        }
    }
}
