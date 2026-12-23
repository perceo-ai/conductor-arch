//! When to read a workspace's checks again, and when to ask GitHub.
//!
//! Git changes arrive as events. What has no event is a check or a run
//! script finishing, and anything that happens on GitHub, so those two are
//! read on a timer. Times are seconds on the app's clock.

use crate::domain::workspace::{PullRequestState, WorkspaceFacts};

/// How often the summary is re-read while a check or the run script runs.
pub const SUMMARY_BUSY_EVERY: f64 = 10.0;
/// How often otherwise: a backstop behind the events.
pub const SUMMARY_IDLE_EVERY: f64 = 60.0;
/// How often the pull request is re-read from GitHub.
pub const SYNC_EVERY: f64 = 60.0;

/// When the summary read at `read_at` is due again. Never while the window
/// is in the background: nobody is looking, and focus re-reads it.
#[must_use]
pub fn summary_due(read_at: f64, busy: bool, window_focused: bool) -> Option<f64> {
    let every = if busy {
        SUMMARY_BUSY_EVERY
    } else {
        SUMMARY_IDLE_EVERY
    };
    window_focused.then_some(read_at + every)
}

/// Whether asking GitHub about this workspace can turn anything up.
///
/// An open pull request: yes, its checks finish long after the push. No pull
/// request but a branch with work on it: yes, because one opened outside the
/// app is only found by asking. Merged, closed, or nothing to open one for:
/// no.
#[must_use]
pub fn worth_syncing(facts: &WorkspaceFacts) -> bool {
    match facts.pull_request {
        Some(pr) => pr.state == PullRequestState::Open,
        None => facts.has_diff(),
    }
}
