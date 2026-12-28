//! Copy for the pull request strip, the Checks panel and the review button.
//!
//! One word per thing: "pull request", never "PR". Every button here asks
//! the agent rather than running git itself, and its tooltip says so.

use archductor_core::github_pr::PullRequestCheckCounts;

use crate::domain::pull_request::{Action, Outcome, ReviewDecision, Standing, Strip};
use crate::domain::{GitState, GitStateKind};

/// What a screen reader calls the strip.
pub const STRIP: &str = "Pull request";
pub const OPEN_IN_BROWSER: &str = "Open the pull request in the browser";
pub const ASKING: &str = "Asking the agent…";
pub const NOTHING_TO_DO: &str = "Nothing has changed on this branch yet";
pub const ALREADY_ASKING: &str = "Waiting for the last request to reach the agent";

/// The chats a request starts when the workspace has none to put it in.
pub const GIT_CHAT: &str = "Git control";
pub const REVIEW_CHAT: &str = "Pull request review";

pub const REVIEW: &str = "Review";
pub const REVIEW_HELP: &str = "Asks the agent in chat to review this branch and say what it needs";

/// After a merge: the same workspace and chats, on a new branch. Short, as
/// the word "Merged" stands beside it in a narrow column.
pub const CONTINUE: &str = "New branch";
pub const CONTINUE_HELP: &str = "Continue in this workspace on a new branch from the latest base. The chats and the old branch stay.";
pub const CONTINUING: &str = "Starting…";
pub const CONTINUED: &str = "Ready on a new branch";
pub const NOT_CONTINUED: &str = "No new branch was started";

/// Where the finished work went.
#[must_use]
pub fn old_branch_kept(branch: &str) -> String {
    format!("{branch} is still there")
}

pub const NOT_ASKED: &str = "The agent could not be asked";

/// The number on the strip's link: `#42`.
#[must_use]
pub fn number(pull_request: i64) -> String {
    format!("#{pull_request}")
}

/// Where the pull request stands, in a few words.
#[must_use]
pub fn title(strip: &Strip) -> String {
    match strip.standing {
        Standing::Conflict => "Conflicts with another workspace".to_owned(),
        Standing::Git(GitStateKind::Merged) => "Merged".to_owned(),
        Standing::Git(GitStateKind::Closed) => "Closed".to_owned(),
        Standing::Git(kind) => super::sidebar::git_title(GitState {
            kind,
            pull_request: strip.pull_request,
            counts: strip.counts,
        }),
    }
}

/// `19/20 passed, 1 failed`, in the same words the CLI prints.
#[must_use]
pub fn tally(counts: PullRequestCheckCounts) -> String {
    counts.label()
}

/// The title and the tally as one sentence, for the glyph's description.
#[must_use]
pub fn standing(strip: &Strip) -> String {
    match strip.counts.map(tally).filter(|tally| !tally.is_empty()) {
        Some(tally) => format!("{} \u{b7} {tally}", title(strip)),
        None => title(strip),
    }
}

/// The button's label.
#[must_use]
pub const fn action(action: Action) -> &'static str {
    match action {
        Action::CreatePullRequest => "Create pull request",
        Action::Push => "Push",
        Action::ResolveConflicts => "Resolve conflicts",
        Action::FixChecks => "Fix checks",
        Action::UpdateBranch => "Update branch",
        Action::AnswerReview => "Fix comments",
        Action::Review => "Review",
        Action::Merge => "Merge",
    }
}

/// The button's tooltip: what pressing it really does.
#[must_use]
pub const fn action_help(action: Action) -> &'static str {
    match action {
        Action::CreatePullRequest => {
            "Asks the agent in chat to commit, push and open a pull request"
        }
        Action::Push => "Asks the agent in chat to commit what is left and push this branch",
        Action::ResolveConflicts => {
            "Asks the agent in chat to sort out the overlap with the other workspace"
        }
        Action::FixChecks => "Asks the agent in chat to fix the failing checks",
        Action::UpdateBranch => "Asks the agent in chat to bring this branch up to date",
        Action::AnswerReview => "Asks the agent in chat to deal with the open review comments",
        Action::Review => "Asks the agent in chat to look over this pull request",
        Action::Merge => "Asks the agent in chat to merge this pull request",
    }
}

/// The toast after the request reached the chat.
#[must_use]
pub const fn asked(action: Action) -> &'static str {
    match action {
        Action::CreatePullRequest => "Asked the agent to create a pull request",
        Action::Push => "Asked the agent to push this branch",
        Action::ResolveConflicts => "Asked the agent to resolve the conflicts",
        Action::FixChecks => "Asked the agent to fix the checks",
        Action::UpdateBranch => "Asked the agent to update this branch",
        Action::AnswerReview => "Asked the agent to deal with the review comments",
        Action::Review => "Asked the agent to look over the pull request",
        Action::Merge => "Asked the agent to merge the pull request",
    }
}

pub const ASKED_REVIEW: &str = "Asked the agent to review this branch";

/// The next step where the service does it, and "Ship it".
pub mod ship {
    use archductor_core::ship::NextStep;
    use archductor_core::ship::run::StartedBy;

    use crate::domain::pull_request::Notice;

    pub const SHIP: &str = "Ship it";
    pub const SHIP_HELP: &str = "Ship it takes this branch all the way. The agent repairs what is in the way, and Archductor merges once checks and reviews are done.";
    pub const STOP: &str = "Stop";
    pub const STOP_HELP: &str = "Stops shipping. The agent finishes what it is at. A merge GitHub has already accepted can still happen.";
    pub const WITHOUT_REVIEW: &str = "Skip review";
    pub const WITHOUT_REVIEW_HELP: &str = "Ships this pull request without the automatic review. Failed checks and open comments still stop the merge.";
    pub const WORKING: &str = "Working…";
    pub const WORKING_HELP: &str = "Waiting for the last request to be done";

    /// Who started what the strip shows. Only a person can, so far.
    pub const BY_YOU: &str = "By you";
    #[must_use]
    pub fn started_by(who: StartedBy) -> String {
        format!("Started by {}", who.describe())
    }

    /// Where the branch stands and who started shipping it, read out as one.
    #[must_use]
    pub fn standing_started_by(standing: &str, who: StartedBy) -> String {
        format!("{standing}. {}", started_by(who))
    }

    pub const NOT_STARTED: &str = "The branch is not being shipped";
    pub const NOT_STOPPED: &str = "Shipping could not be stopped";
    pub const NOT_DONE: &str = "That was not done";

    /// The button for a step the service does.
    #[must_use]
    pub const fn take(step: &NextStep) -> &'static str {
        match step {
            NextStep::RerunChecks { .. } => "Run again",
            NextStep::MarkReady => "Mark as ready",
            NextStep::Merge { .. } => "Merge",
            _ => "Go on",
        }
    }

    #[must_use]
    pub fn take_help(step: &NextStep) -> String {
        match step {
            NextStep::Merge { head, base } => format!(
                "Merges commit {} into {base}, the one that was checked. Refused if anything has changed since.",
                head.get(..8).unwrap_or(head)
            ),
            _ => step.describe(),
        }
    }

    /// What stands in the way, in a few words.
    #[must_use]
    pub fn notice(notice: &Notice) -> String {
        match notice {
            Notice::BaseConflicts => "Conflicts",
            Notice::ReviewComments => "Comments",
            Notice::LostChecks => "Checks did not run",
            Notice::Draft => "Still a draft",
            Notice::WaitingForReview => "Waiting for the review",
            Notice::MergeQueued => "Waiting to be merged",
            Notice::NewerOnGitHub => "GitHub has newer commits",
            Notice::Approval => "Needs an approval",
            Notice::ReviewBotLate => "Review is late",
            Notice::UnknownCheck => "A check needs a look",
            Notice::Blocked => "GitHub blocks the merge",
            Notice::Shipping(note) => return note.clone(),
            Notice::NeedsYou(why) => return format!("Needs you: {why}"),
        }
        .to_owned()
    }
}

/// The Checks panel.
pub mod checks {
    use super::{Outcome, ReviewDecision};

    pub const PANEL: &str = "Checks";
    pub const REVIEW_SECTION: &str = "Review";
    pub const RUNS_SECTION: &str = "Workflow runs";
    pub const CHECKS_SECTION: &str = "Checks";

    pub const WAITING_FOR_REVIEW: &str = "Waiting for review";
    pub const NO_PULL_REQUEST: &str = "No pull request yet";

    pub const LOADING_RUNS: &str = "Loading workflow runs…";
    pub const NO_RUNS: &str = "No runs for this branch yet";
    pub const RUNS_UNAVAILABLE: &str = "Workflow runs are not available for this branch";
    pub const RUNS_NOT_LOADED: &str = "Workflow runs could not be loaded";

    pub const EMPTY: &str = "Nothing to check yet";
    pub const EMPTY_DETAIL: &str =
        "Checks and workflow runs show up here once this branch is pushed.";
    pub const RELOAD: &str = "Read the checks again";

    pub const LOADING_CHECKS: &str = "Loading checks…";
    pub const NO_CHECKS: &str = "No checks yet";
    pub const CHECKS_NOT_LOADED: &str = "Checks could not be loaded";
    /// A check set up in the repository's settings. The app does not run
    /// these from here, so it has no result to show.
    pub const CONFIGURED: &str = "Not run from here";

    /// What GitHub decided, or what it is waiting for.
    #[must_use]
    pub fn review(decision: &ReviewDecision, has_pull_request: bool) -> String {
        match decision {
            ReviewDecision::Approved => "Approved".to_owned(),
            ReviewDecision::ChangesRequested => "Changes requested".to_owned(),
            ReviewDecision::ReviewRequired => "Review required".to_owned(),
            ReviewDecision::Undecided if has_pull_request => WAITING_FOR_REVIEW.to_owned(),
            ReviewDecision::Undecided => NO_PULL_REQUEST.to_owned(),
            ReviewDecision::Other(words) => sentence(words),
        }
    }

    /// How one check or run ended. `status` is GitHub's own word, used when
    /// this build has no name for the outcome.
    #[must_use]
    pub fn outcome(outcome: Outcome, status: &str) -> String {
        match outcome {
            Outcome::Passed => "Passed".to_owned(),
            Outcome::Failed => "Failed".to_owned(),
            Outcome::Running => "Running".to_owned(),
            Outcome::Skipped => "Skipped".to_owned(),
            Outcome::Cancelled => "Cancelled".to_owned(),
            Outcome::Unknown if status.is_empty() => "No result".to_owned(),
            Outcome::Unknown => sentence(status),
        }
    }

    /// A run's number as GitHub shows it: `#128`.
    #[must_use]
    pub fn run_number(number: i64) -> String {
        format!("#{number}")
    }

    #[must_use]
    pub fn open_run(name: &str) -> String {
        format!("Open the {name} run on GitHub")
    }

    #[must_use]
    pub fn open_check(name: &str) -> String {
        format!("Open the {name} check in the browser")
    }

    pub const LOG: &str = "End of the log";
    pub const NO_LOG: &str = "There is no log for this one";
    pub const LOADING_WHY: &str = "Asking GitHub why…";
    pub const WHY_NOT_LOADED: &str = "GitHub could not say why";
    pub const RUNNING_AGAIN: &str = "Running the check again";
    pub const NOT_RUN_AGAIN: &str = "The check could not be run again";

    #[must_use]
    pub fn run_again(name: &str) -> String {
        format!("Run {name} again")
    }

    #[must_use]
    pub fn show_why(name: &str) -> String {
        format!("Show why {name} stopped")
    }

    #[must_use]
    pub fn hide_why(name: &str) -> String {
        format!("Hide why {name} stopped")
    }

    /// What a screen reader calls the explanation under a row.
    #[must_use]
    pub fn why(name: &str) -> String {
        format!("Why {name} stopped")
    }

    /// Where a job stopped, as far as GitHub says.
    #[must_use]
    pub fn stopped_at(step: Option<&str>, runner: Option<&str>) -> Option<String> {
        match (step, runner) {
            (Some(step), Some(runner)) => Some(format!("Stopped at {step}, on {runner}")),
            (Some(step), None) => Some(format!("Stopped at {step}")),
            (None, Some(runner)) => Some(format!("Ran on {runner}")),
            (None, None) => None,
        }
    }

    /// One row, read out whole: `build, passed`.
    #[must_use]
    pub fn row(name: &str, result: &str) -> String {
        format!("{name}, {}", result.to_lowercase())
    }

    /// GitHub's lower-case words with a capital at the start.
    fn sentence(words: &str) -> String {
        let mut letters = words.replace('_', " ").chars().collect::<Vec<_>>();
        if let Some(first) = letters.first_mut() {
            *first = first.to_ascii_uppercase();
        }
        letters.into_iter().collect()
    }

    #[cfg(test)]
    mod tests {
        use super::{outcome, review};
        use crate::domain::pull_request::{Outcome, ReviewDecision};

        #[test]
        fn unknown_words_are_shown_as_a_sentence() {
            assert_eq!(
                outcome(Outcome::Unknown, "action required"),
                "Action required"
            );
            assert_eq!(outcome(Outcome::Unknown, ""), "No result");
            assert_eq!(
                review(&ReviewDecision::Other("dismissed by bot".into()), true),
                "Dismissed by bot"
            );
            assert_eq!(
                review(&ReviewDecision::Undecided, true),
                "Waiting for review"
            );
            assert_eq!(
                review(&ReviewDecision::Undecided, false),
                "No pull request yet"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{action, action_help, asked, standing, title};
    use crate::domain::GitStateKind;
    use crate::domain::pull_request::{Action, Standing, Strip};
    use archductor_core::github_pr::PullRequestCheckCounts;

    fn strip(standing: Standing) -> Strip {
        Strip {
            standing,
            pull_request: Some(7),
            counts: None,
        }
    }

    /// The label column of the action table: one honest label per action,
    /// and a tooltip that says the agent is the one who acts.
    #[test]
    fn every_action_is_labelled_and_says_it_asks_the_agent() {
        let labels: Vec<&str> = Action::ALL.into_iter().map(action).collect();
        assert_eq!(
            labels,
            [
                "Create pull request",
                "Push",
                "Resolve conflicts",
                "Fix checks",
                "Update branch",
                "Fix comments",
                "Review",
                "Merge",
            ]
        );
        for each in Action::ALL {
            assert!(action_help(each).starts_with("Asks the agent in chat"));
            assert!(asked(each).starts_with("Asked the agent"));
        }
    }

    #[test]
    fn titles_follow_the_sidebar_except_where_the_number_is_already_shown() {
        assert_eq!(
            title(&strip(Standing::Conflict)),
            "Conflicts with another workspace"
        );
        assert_eq!(title(&strip(Standing::Git(GitStateKind::Merged))), "Merged");
        assert_eq!(title(&strip(Standing::Git(GitStateKind::Closed))), "Closed");
        assert_eq!(
            title(&strip(Standing::Git(GitStateKind::BehindBase))),
            "Behind base"
        );
        let failing = Strip {
            counts: Some(PullRequestCheckCounts {
                total: 20,
                passed: 19,
                failed: 1,
                pending: 0,
                skipped: 0,
                cancelled: 0,
            }),
            ..strip(Standing::Git(GitStateKind::ChecksFailed))
        };
        assert_eq!(
            standing(&failing),
            "Checks failing · 19/20 passed, 1 failed"
        );
        let skipped = Strip {
            counts: Some(PullRequestCheckCounts {
                total: 2,
                passed: 0,
                failed: 0,
                pending: 0,
                skipped: 2,
                cancelled: 0,
            }),
            ..strip(Standing::Git(GitStateKind::ChecksUnknown))
        };
        assert_eq!(standing(&skipped), "Checks skipped · 2 skipped");
    }
}
