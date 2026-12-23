//! The daemon's checks summary for one workspace, typed.

use archductor_core::archcar::protocol::ArchcarChecksSummary;
use archductor_core::github_pr::PullRequestCheckCounts;

use crate::domain::workspace::CheckVerdict;

/// The typed reading of one [`ArchcarChecksSummary`]: only what the pull
/// request strip and the Checks panel use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChecksSummary {
    /// What the local check script says, when it says anything. A script
    /// that has finished says nothing: its exit is not a verdict on the pull
    /// request's revision, so GitHub's rollup stands.
    pub local: Option<CheckVerdict>,
    /// A check or the run script is running, so the summary will change soon
    /// with no event to announce it.
    pub busy: bool,
    /// Commits not pushed yet. `None` when the branch has no upstream.
    pub commits_ahead: Option<usize>,
    /// Commits the branch has that its base does not.
    pub commits_ahead_of_base: usize,
    pub commits_behind: Option<usize>,
    pub pull_request: Option<i64>,
    /// GitHub's rollup at the last sync.
    pub rollup: Option<CheckVerdict>,
    pub counts: Option<PullRequestCheckCounts>,
    /// Other workspaces whose changes overlap this one's files.
    pub conflicting_workspaces: usize,
}

/// Whether a script's process state means it is still going.
fn is_running(status: Option<&str>) -> bool {
    status.is_some_and(|status| status.eq_ignore_ascii_case("running"))
}

/// A finished script: its state is about the process, not the result.
fn is_finished(status: &str) -> bool {
    status.eq_ignore_ascii_case("exited") || status.eq_ignore_ascii_case("stopped")
}

impl ChecksSummary {
    #[must_use]
    pub fn from_wire(summary: &ArchcarChecksSummary) -> Self {
        let check = summary.check_status.as_deref();
        Self {
            local: check
                .filter(|status| !status.is_empty() && !is_finished(status))
                .map(|status| CheckVerdict::parse(Some(status))),
            busy: is_running(check) || is_running(summary.run_status.as_deref()),
            commits_ahead: summary.branch_ahead,
            commits_ahead_of_base: summary.source_branch_ahead,
            commits_behind: summary.branch_behind,
            pull_request: summary.pull_request_number,
            rollup: summary
                .pull_request_checks
                .as_deref()
                .map(|checks| CheckVerdict::parse(Some(checks))),
            counts: summary.pull_request_check_counts,
            conflicting_workspaces: summary.conflicting_workspaces,
        }
    }
}
