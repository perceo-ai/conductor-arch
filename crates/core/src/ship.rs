//! The one step that brings a branch closer to being merged.
//!
//! [`next_step`] only decides; it reads nothing and changes nothing. The
//! button in the pull request strip shows its answer, and "Ship it" follows it
//! until there is nothing left to do, so the two cannot disagree.
//!
//! A merge is offered for one commit: the one whose checks and reviews were
//! looked at. Anything not understood counts as "not yet", never as "go".

use serde::{Deserialize, Serialize};

pub mod drive;
pub mod facts;
mod github;
pub mod run;

/// What one check said about the commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckOutcome {
    Passed,
    /// Skipped or neutral: GitHub merges past it.
    Skipped,
    Running,
    Failed,
    /// Ended without a verdict: cancelled, or no machine ever picked it up.
    /// The code is not at fault, so it is run again and not "fixed".
    NoVerdict,
    /// A word this version does not know.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckFact {
    pub name: String,
    pub outcome: CheckOutcome,
    /// The workflow run it belongs to; `None` for a check from elsewhere.
    pub run: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestStanding {
    Open,
    Merged,
    Closed,
}

/// Where the automatic reviewer stands with the head commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewBot {
    /// The repository has none, so there is nothing to wait for.
    Absent,
    /// It has not looked at this commit yet.
    Waiting,
    /// It should have answered by now.
    Late,
    Settled,
}

/// What GitHub says about merging the branch into its base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeability {
    Clean,
    Conflicts,
    Behind,
    /// A rule of the repository stands in the way.
    Blocked,
    /// GitHub is still working it out, or gave an answer not known here.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestFacts {
    pub standing: PullRequestStanding,
    /// The commit all of the facts below are about.
    pub head: String,
    /// Since when it can be judged, in epoch seconds: it was pushed then, or
    /// the pull request was marked ready, reopened or given another base.
    pub since: i64,
    /// The branch it would be merged into.
    pub base: String,
    pub draft: bool,
    pub mergeability: Mergeability,
    pub checks: Vec<CheckFact>,
    /// Whether the list of checks can be believed to be whole. Right after a
    /// push it cannot: GitHub has not listed all of them yet.
    pub checks_listed: bool,
    /// The workflow runs that have not ended. More checks may still come from
    /// them, even while every listed one is green.
    pub open_runs: Vec<i64>,
    pub unresolved_threads: usize,
    pub changes_requested: bool,
    pub approval_missing: bool,
    pub review_bot: ReviewBot,
    /// GitHub has accepted the merge and will do it when its queue gets there.
    pub merge_queued: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchFacts {
    pub head: String,
    pub uncommitted: bool,
    /// Commits GitHub does not have.
    pub unpushed: bool,
    /// Whether the branch has anything its base has not.
    pub has_changes: bool,
    pub pull_request: Option<PullRequestFacts>,
}

/// Why only a person can go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedsPerson {
    /// The pull request was closed without merging.
    Closed,
    /// GitHub has a commit this workspace has not.
    NewerOnGitHub,
    Approval,
    ReviewBotLate,
    /// A check waits for a person, or its answer is not known here.
    UnknownCheck,
    /// A rule of the repository that nothing here explains.
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum NextStep {
    NothingToShip,
    CreatePullRequest,
    /// Commit what is left, and push.
    Push,
    ResolveConflicts,
    FixChecks {
        checks: Vec<String>,
    },
    RerunChecks {
        checks: Vec<String>,
        /// The workflow runs to ask for them. Empty when none of the checks
        /// can be started again from here.
        runs: Vec<i64>,
    },
    AnswerReview {
        threads: usize,
    },
    UpdateBranch,
    /// Empty when GitHub may list more checks than it has so far.
    WaitForChecks {
        checks: Vec<String>,
    },
    MarkReady,
    WaitForReview,
    /// GitHub has not said yet whether the branch can be merged.
    WaitForGitHub,
    Merge {
        head: String,
        base: String,
    },
    WaitForMerge,
    NeedsPerson {
        reason: NeedsPerson,
    },
    Merged,
}

impl NextStep {
    /// What has to happen, in words for a person.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::NothingToShip => "There is nothing to ship: the branch has no changes".to_owned(),
            Self::CreatePullRequest => "Create the pull request".to_owned(),
            Self::Push => "Commit and push the latest changes".to_owned(),
            Self::ResolveConflicts => "Resolve the conflicts with the base branch".to_owned(),
            Self::FixChecks { checks } => format!("Fix the failed checks: {}", some_of(checks)),
            Self::RerunChecks { checks, runs } if runs.is_empty() => format!(
                "Start these checks again where they run, they ended without a result: {}",
                some_of(checks)
            ),
            Self::RerunChecks { checks, .. } => format!(
                "Run the checks again that ended without a result: {}",
                some_of(checks)
            ),
            Self::AnswerReview { threads: 0 } => "Make the changes the review asks for".to_owned(),
            Self::AnswerReview { threads: 1 } => "Resolve the open review comment".to_owned(),
            Self::AnswerReview { threads } => format!("Resolve the {threads} open review comments"),
            Self::UpdateBranch => "Bring the branch up to date with its base".to_owned(),
            Self::WaitForChecks { checks } if checks.is_empty() => {
                "Wait until GitHub has listed all checks".to_owned()
            }
            Self::WaitForChecks { checks } => format!("Wait for the checks: {}", some_of(checks)),
            Self::MarkReady => "Mark the pull request as ready for review".to_owned(),
            Self::WaitForReview => "Wait for the automatic review of this commit".to_owned(),
            Self::WaitForGitHub => {
                "Wait until GitHub knows whether the branch can be merged".to_owned()
            }
            Self::Merge { head, base } => {
                format!("Merge commit {} into {base}", head.get(..8).unwrap_or(head))
            }
            Self::WaitForMerge => "Wait: GitHub has accepted the merge and has it queued".to_owned(),
            Self::NeedsPerson { reason } => match reason {
                NeedsPerson::Closed => "The pull request was closed without merging",
                NeedsPerson::NewerOnGitHub => {
                    "GitHub has commits that this workspace does not have. Look at them and pull"
                }
                NeedsPerson::Approval => "Someone has to approve the pull request",
                NeedsPerson::ReviewBotLate => {
                    "The automatic review of this commit did not come. Decide whether to go on without it"
                }
                NeedsPerson::UnknownCheck => {
                    "A check waits for someone, or its result is not one Archductor knows. Look at the checks on GitHub"
                }
                NeedsPerson::Blocked => {
                    "GitHub does not allow the merge and does not say why. Look at the pull request"
                }
            }
            .to_owned(),
            Self::Merged => "The pull request is merged".to_owned(),
        }
    }
}

/// The first three names, and how many more there are.
fn some_of(names: &[String]) -> String {
    const SHOWN: usize = 3;
    let shown = names[..names.len().min(SHOWN)].join(", ");
    match names.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// The first thing that stands between the branch and its merge.
///
/// Work comes before waiting: a failed check is fixed while others still run,
/// and the branch is brought up to date before its checks are waited for,
/// since both start the checks again.
#[must_use]
pub fn next_step(branch: &BranchFacts) -> NextStep {
    let Some(pr) = &branch.pull_request else {
        return if branch.has_changes || branch.uncommitted {
            NextStep::CreatePullRequest
        } else {
            NextStep::NothingToShip
        };
    };
    match pr.standing {
        PullRequestStanding::Merged => return NextStep::Merged,
        PullRequestStanding::Closed => return needs(NeedsPerson::Closed),
        PullRequestStanding::Open => {}
    }
    if branch.uncommitted || branch.unpushed {
        return NextStep::Push;
    }
    if branch.head != pr.head {
        return needs(NeedsPerson::NewerOnGitHub);
    }
    if pr.merge_queued {
        return NextStep::WaitForMerge;
    }
    if pr.mergeability == Mergeability::Conflicts {
        return NextStep::ResolveConflicts;
    }
    let failed = named(pr, &[CheckOutcome::Failed]);
    if !failed.is_empty() {
        return NextStep::FixChecks { checks: failed };
    }
    if pr.unresolved_threads > 0 || pr.changes_requested {
        return NextStep::AnswerReview {
            threads: pr.unresolved_threads,
        };
    }
    if pr.mergeability == Mergeability::Behind {
        return NextStep::UpdateBranch;
    }
    if let Some(rerun) = rerun(pr) {
        return rerun;
    }
    let running = named(pr, &[CheckOutcome::Running]);
    if !running.is_empty() || !pr.checks_listed || !pr.open_runs.is_empty() {
        return NextStep::WaitForChecks { checks: running };
    }
    // Nothing runs any more, so waiting would not change it.
    if !named(pr, &[CheckOutcome::Unknown]).is_empty() {
        return needs(NeedsPerson::UnknownCheck);
    }
    // Before the reviewers are waited for: many leave a draft alone.
    if pr.draft {
        return NextStep::MarkReady;
    }
    match pr.review_bot {
        ReviewBot::Waiting => return NextStep::WaitForReview,
        ReviewBot::Late => return needs(NeedsPerson::ReviewBotLate),
        ReviewBot::Absent | ReviewBot::Settled => {}
    }
    if pr.approval_missing {
        return needs(NeedsPerson::Approval);
    }
    match pr.mergeability {
        Mergeability::Clean => NextStep::Merge {
            head: pr.head.clone(),
            base: pr.base.clone(),
        },
        Mergeability::Blocked => needs(NeedsPerson::Blocked),
        Mergeability::Unknown => NextStep::WaitForGitHub,
        // Both returned above.
        Mergeability::Conflicts => NextStep::ResolveConflicts,
        Mergeability::Behind => NextStep::UpdateBranch,
    }
}

/// GitHub starts checks again only once their whole run has ended, so while
/// another check of it still runs there is nothing to do but wait.
fn rerun(pr: &PullRequestFacts) -> Option<NextStep> {
    let still_running = |run: Option<i64>| {
        run.is_some_and(|run| {
            pr.open_runs.contains(&run)
                || pr
                    .checks
                    .iter()
                    .any(|check| check.run == Some(run) && check.outcome == CheckOutcome::Running)
        })
    };
    let lost: Vec<&CheckFact> = pr
        .checks
        .iter()
        .filter(|check| check.outcome == CheckOutcome::NoVerdict && !still_running(check.run))
        .collect();
    if lost.is_empty() {
        return None;
    }
    let mut runs: Vec<i64> = lost.iter().filter_map(|check| check.run).collect();
    runs.sort_unstable();
    runs.dedup();
    Some(NextStep::RerunChecks {
        checks: lost.iter().map(|check| check.name.clone()).collect(),
        runs,
    })
}

const fn needs(reason: NeedsPerson) -> NextStep {
    NextStep::NeedsPerson { reason }
}

fn named(pr: &PullRequestFacts, outcomes: &[CheckOutcome]) -> Vec<String> {
    pr.checks
        .iter()
        .filter(|check| outcomes.contains(&check.outcome))
        .map(|check| check.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, outcome: CheckOutcome) -> CheckFact {
        CheckFact {
            name: name.to_owned(),
            outcome,
            run: Some(5),
        }
    }

    /// A pull request with nothing in its way.
    fn ready() -> BranchFacts {
        BranchFacts {
            head: "aaa".to_owned(),
            uncommitted: false,
            unpushed: false,
            has_changes: true,
            pull_request: Some(PullRequestFacts {
                standing: PullRequestStanding::Open,
                head: "aaa".to_owned(),
                since: 0,
                base: "main".to_owned(),
                draft: false,
                mergeability: Mergeability::Clean,
                checks: vec![
                    check("build", CheckOutcome::Passed),
                    check("docs", CheckOutcome::Skipped),
                ],
                checks_listed: true,
                open_runs: vec![],
                unresolved_threads: 0,
                changes_requested: false,
                approval_missing: false,
                review_bot: ReviewBot::Settled,
                merge_queued: false,
            }),
        }
    }

    fn with(change: impl FnOnce(&mut PullRequestFacts)) -> NextStep {
        let mut branch = ready();
        change(branch.pull_request.as_mut().unwrap());
        next_step(&branch)
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn a_settled_pull_request_is_merged_at_the_commit_that_was_checked() {
        assert_eq!(
            next_step(&ready()),
            NextStep::Merge {
                head: "aaa".to_owned(),
                base: "main".to_owned(),
            }
        );
    }

    #[test]
    fn a_branch_without_a_pull_request_gets_one_only_when_it_has_work() {
        let mut branch = ready();
        branch.pull_request = None;
        assert_eq!(next_step(&branch), NextStep::CreatePullRequest);
        branch.has_changes = false;
        assert_eq!(next_step(&branch), NextStep::NothingToShip);
        branch.uncommitted = true;
        assert_eq!(next_step(&branch), NextStep::CreatePullRequest);
    }

    #[test]
    fn work_github_does_not_have_is_pushed_first() {
        let mut branch = ready();
        branch.unpushed = true;
        branch.head = "bbb".to_owned();
        assert_eq!(next_step(&branch), NextStep::Push);
        let mut branch = ready();
        branch.uncommitted = true;
        assert_eq!(next_step(&branch), NextStep::Push);
    }

    #[test]
    fn a_commit_someone_else_pushed_is_never_merged_unseen() {
        assert_eq!(
            with(|pr| pr.head = "ccc".to_owned()),
            needs(NeedsPerson::NewerOnGitHub)
        );
    }

    #[test]
    fn a_failure_is_fixed_without_waiting_for_the_other_checks() {
        assert_eq!(
            with(|pr| pr.checks = vec![
                check("slow", CheckOutcome::Running),
                check("lint", CheckOutcome::Failed),
                check("mac", CheckOutcome::NoVerdict),
            ]),
            NextStep::FixChecks {
                checks: names(&["lint"])
            }
        );
    }

    #[test]
    fn a_check_without_a_verdict_is_run_again_and_not_fixed() {
        assert_eq!(
            with(|pr| pr.checks.push(check("mac", CheckOutcome::NoVerdict))),
            NextStep::RerunChecks {
                checks: names(&["mac"]),
                runs: vec![5],
            }
        );
        // Not before the rest of its run has ended.
        assert_eq!(
            with(|pr| pr.checks.extend([
                check("mac", CheckOutcome::NoVerdict),
                check("slow", CheckOutcome::Running),
            ])),
            NextStep::WaitForChecks {
                checks: names(&["slow"])
            }
        );
    }

    #[test]
    fn an_unknown_answer_is_a_persons_once_nothing_runs_any_more() {
        assert_eq!(
            with(|pr| pr.checks.push(check("new", CheckOutcome::Unknown))),
            needs(NeedsPerson::UnknownCheck)
        );
        assert_eq!(
            with(|pr| pr.checks.extend([
                check("new", CheckOutcome::Unknown),
                check("slow", CheckOutcome::Running),
            ])),
            NextStep::WaitForChecks {
                checks: names(&["slow"])
            }
        );
    }

    #[test]
    fn green_checks_are_not_enough_while_more_can_come() {
        // One quick check is green, and GitHub has not listed the others yet.
        assert_eq!(
            with(|pr| pr.checks_listed = false),
            NextStep::WaitForChecks { checks: vec![] }
        );
        // All listed ones are green, and their run goes on to its next jobs.
        assert_eq!(
            with(|pr| pr.open_runs = vec![5]),
            NextStep::WaitForChecks { checks: vec![] }
        );
        // A lost check of that run cannot be started again yet either.
        assert_eq!(
            with(|pr| {
                pr.open_runs = vec![5];
                pr.checks.push(check("mac", CheckOutcome::NoVerdict));
            }),
            NextStep::WaitForChecks { checks: vec![] }
        );
        assert_eq!(
            with(|pr| {
                pr.checks.clear();
                pr.checks_listed = false;
            }),
            NextStep::WaitForChecks { checks: vec![] }
        );
    }

    #[test]
    fn a_repository_without_checks_can_still_ship() {
        assert!(matches!(
            with(|pr| pr.checks.clear()),
            NextStep::Merge { .. }
        ));
    }

    #[test]
    fn comments_block_whether_or_not_changes_were_requested() {
        assert_eq!(
            with(|pr| pr.unresolved_threads = 2),
            NextStep::AnswerReview { threads: 2 }
        );
        assert_eq!(
            with(|pr| pr.changes_requested = true),
            NextStep::AnswerReview { threads: 0 }
        );
    }

    #[test]
    fn an_old_branch_is_updated_before_its_checks_are_waited_for() {
        assert_eq!(
            with(|pr| {
                pr.mergeability = Mergeability::Behind;
                pr.checks.push(check("slow", CheckOutcome::Running));
            }),
            NextStep::UpdateBranch
        );
        assert_eq!(
            with(|pr| pr.mergeability = Mergeability::Conflicts),
            NextStep::ResolveConflicts
        );
    }

    #[test]
    fn a_draft_is_marked_ready_only_once_its_checks_are_green() {
        assert_eq!(
            with(|pr| {
                pr.draft = true;
                pr.review_bot = ReviewBot::Waiting;
            }),
            NextStep::MarkReady
        );
        assert!(matches!(
            with(|pr| {
                pr.draft = true;
                pr.checks.push(check("slow", CheckOutcome::Running));
            }),
            NextStep::WaitForChecks { .. }
        ));
    }

    #[test]
    fn the_review_bot_is_waited_for_and_asked_about_when_late() {
        assert_eq!(
            with(|pr| pr.review_bot = ReviewBot::Waiting),
            NextStep::WaitForReview
        );
        assert_eq!(
            with(|pr| pr.review_bot = ReviewBot::Late),
            needs(NeedsPerson::ReviewBotLate)
        );
        assert!(matches!(
            with(|pr| pr.review_bot = ReviewBot::Absent),
            NextStep::Merge { .. }
        ));
    }

    #[test]
    fn what_github_does_not_allow_or_explain_is_not_merged() {
        assert_eq!(
            with(|pr| pr.approval_missing = true),
            needs(NeedsPerson::Approval)
        );
        assert_eq!(
            with(|pr| pr.mergeability = Mergeability::Blocked),
            needs(NeedsPerson::Blocked)
        );
        assert_eq!(
            with(|pr| pr.mergeability = Mergeability::Unknown),
            NextStep::WaitForGitHub
        );
    }

    #[test]
    fn a_long_list_of_checks_is_cut_short_in_words() {
        let wait = |checks: &[&str]| {
            NextStep::WaitForChecks {
                checks: names(checks),
            }
            .describe()
        };
        assert_eq!(wait(&["a", "b", "c"]), "Wait for the checks: a, b, c");
        assert_eq!(
            wait(&["a", "b", "c", "d", "e"]),
            "Wait for the checks: a, b, c and 2 more"
        );
        assert_eq!(wait(&[]), "Wait until GitHub has listed all checks");
    }

    #[test]
    fn a_queued_merge_is_not_a_finished_one() {
        assert_eq!(with(|pr| pr.merge_queued = true), NextStep::WaitForMerge);
        assert_eq!(
            with(|pr| pr.standing = PullRequestStanding::Merged),
            NextStep::Merged
        );
        assert_eq!(
            with(|pr| pr.standing = PullRequestStanding::Closed),
            needs(NeedsPerson::Closed)
        );
    }
}
