//! How one check or one workflow run ended. The rollup of many is
//! [`CheckVerdict`](crate::domain::workspace::CheckVerdict).

use archductor_core::github_actions::WorkflowRun;
use archductor_core::github_pr::PullRequestCheckRun;

/// How many workflow runs the Checks panel lists.
pub const SHOWN_RUNS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    Passed,
    Failed,
    Running,
    /// Ran to a result that neither blocks nor counts as a pass.
    Skipped,
    Cancelled,
    /// A status this build does not know.
    Unknown,
}

impl Outcome {
    /// A pull request check, by core's own reading of its status, so the app
    /// and the CLI count the same checks as failing.
    #[must_use]
    pub fn of_check(status: &str) -> Self {
        let check = PullRequestCheckRun {
            name: String::new(),
            status: status.to_owned(),
            detail: None,
        };
        if check.is_failure() {
            Self::Failed
        } else if check.is_pending() {
            Self::Running
        } else if check.is_success() {
            Self::Passed
        } else if check.is_skipped() {
            Self::Skipped
        } else if check.is_cancelled() {
            Self::Cancelled
        } else {
            Self::Unknown
        }
    }
}

/// A GitHub Actions run. A queued run counts as running: the branch is not
/// settled yet. A cancelled or skipped one needs nobody, so it is neither a
/// pass nor a failure.
#[must_use]
pub fn run_outcome(run: &WorkflowRun) -> Outcome {
    if run.is_success() {
        return Outcome::Passed;
    }
    if run.is_failure() {
        return Outcome::Failed;
    }
    if run.is_running() || run.status != "completed" {
        return Outcome::Running;
    }
    match run.conclusion.as_str() {
        "cancelled" => Outcome::Cancelled,
        "skipped" | "neutral" => Outcome::Skipped,
        _ => Outcome::Unknown,
    }
}
