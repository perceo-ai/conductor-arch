//! Reads what [`next_step`](super::next_step) needs to know about a pull
//! request from one GitHub answer, so that the checks, the comments and the
//! commit can never come from different moments.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use serde_json::Value;

use super::{
    CheckFact, CheckOutcome, Mergeability, PullRequestFacts, PullRequestStanding, ReviewBot,
};

/// Asks for one pull request, and for the last merged ones to learn whether an
/// automatic reviewer works here.
pub const PULL_REQUEST_QUERY: &str = "\
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      state isDraft isInMergeQueue headRefOid baseRefName mergeable mergeStateStatus reviewDecision updatedAt
      reviewThreads(first: 100) { pageInfo { hasNextPage } nodes { isResolved } }
      timelineItems(last: 1, itemTypes: [READY_FOR_REVIEW_EVENT, REOPENED_EVENT, BASE_REF_CHANGED_EVENT]) {
        nodes {
          ... on ReadyForReviewEvent { createdAt }
          ... on ReopenedEvent { createdAt }
          ... on BaseRefChangedEvent { createdAt }
        }
      }
      commits(last: 1) { nodes { commit {
        oid committedDate
        checkSuites(first: 100) { pageInfo { hasNextPage } nodes {
          status conclusion workflowRun { databaseId event workflow { databaseId name } }
        } }
        statusCheckRollup { contexts(first: 100) { pageInfo { hasNextPage } nodes {
          __typename
          ... on CheckRun {
            name status conclusion startedAt completedAt
            checkSuite { workflowRun { databaseId } }
          }
          ... on StatusContext { context state }
        } } }
      } } }
      reviews(last: 50) { nodes { author { __typename login } state body commit { oid } } }
      comments(last: 50) { nodes { author { __typename login } body } }
    }
    pullRequests(last: 10, states: MERGED) { nodes {
      reviews(last: 10) { nodes { author { __typename login } state body commit { oid } } }
      comments(last: 20) { nodes { author { __typename login } body } }
    } }
  }
}";

/// GitHub needs a moment after a push to list the checks of the new commit.
const CHECKS_LISTED_AFTER_SECONDS: i64 = 180;
/// How long the automatic reviewer has for the final commit.
const REVIEW_BOT_SECONDS: i64 = 600;

/// `seen` is the commit at the caller's last look and when it was first there;
/// another one is new now. Without it the last change of the pull request
/// counts, which is never earlier than the push: a doubt makes it wait longer,
/// not shorter.
///
/// Marking a draft ready, reopening it and changing its base start checks and
/// reviews for the same commit, so the time counts from there again.
pub fn parse_pull_request_facts(
    answer: &str,
    seen: Option<(&str, i64)>,
    now: i64,
) -> Result<PullRequestFacts> {
    let answer: Value = serde_json::from_str(answer).context("parse GitHub's answer")?;
    let repository = &answer["data"]["repository"];
    let pr = &repository["pullRequest"];
    let head = text(&pr["headRefOid"])
        .context("GitHub did not name the head commit of the pull request")?;
    let commit = &pr["commits"]["nodes"][0]["commit"];
    // Read in one go, yet a push in between would mix two commits.
    anyhow::ensure!(
        text(&commit["oid"]) == Some(head),
        "GitHub answered with the checks of another commit than {head}"
    );
    let since = seen
        .map(|(commit, since)| if commit == head { since } else { now })
        .or_else(|| latest(&[&commit["committedDate"], &pr["updatedAt"]]))
        .unwrap_or(now);
    let started_anew = pr["timelineItems"]["nodes"]
        .as_array()
        .context("GitHub left out the events of the pull request")?
        .iter()
        .filter_map(|event| latest(&[&event["createdAt"]]))
        .max();
    let since = started_anew.map_or(since, |event| event.max(since));
    let mut checks = checks(&commit["statusCheckRollup"]["contexts"]);
    let (open_runs, without_checks) = workflow_runs(&commit["checkSuites"], &checks)?;
    checks.extend(without_checks);
    Ok(PullRequestFacts {
        standing: match text(&pr["state"]) {
            Some("MERGED") => PullRequestStanding::Merged,
            Some("CLOSED") => PullRequestStanding::Closed,
            Some("OPEN") => PullRequestStanding::Open,
            other => anyhow::bail!("GitHub answered with an unknown state: {other:?}"),
        },
        head: head.to_owned(),
        since,
        base: text(&pr["baseRefName"])
            .context("GitHub did not name the base of the pull request")?
            .to_owned(),
        // Whatever cannot be read must not look ready.
        draft: pr["isDraft"].as_bool().context("GitHub left out isDraft")?,
        mergeability: mergeability(pr),
        checks,
        checks_listed: now >= since + CHECKS_LISTED_AFTER_SECONDS,
        open_runs,
        unresolved_threads: unresolved_threads(&pr["reviewThreads"])?,
        changes_requested: text(&pr["reviewDecision"]) == Some("CHANGES_REQUESTED"),
        approval_missing: text(&pr["reviewDecision"]) == Some("REVIEW_REQUIRED"),
        review_bot: review_bot(repository, head, now < since + REVIEW_BOT_SECONDS),
        merge_queued: pr["isInMergeQueue"].as_bool().unwrap_or(false),
    })
}

fn mergeability(pr: &Value) -> Mergeability {
    if text(&pr["mergeable"]) == Some("CONFLICTING") {
        return Mergeability::Conflicts;
    }
    match text(&pr["mergeStateStatus"]) {
        // Unstable means that a check nobody requires is not green. The checks
        // are judged one by one, required or not.
        Some("CLEAN" | "HAS_HOOKS" | "UNSTABLE") => Mergeability::Clean,
        Some("DIRTY") => Mergeability::Conflicts,
        Some("BEHIND") => Mergeability::Behind,
        Some("BLOCKED") => Mergeability::Blocked,
        _ => Mergeability::Unknown,
    }
}

/// A list longer than one page counts as having one more open entry, since the
/// rest was not read.
fn unresolved_threads(threads: &Value) -> Result<usize> {
    let open = threads["nodes"]
        .as_array()
        .context("GitHub left out the review threads")?
        .iter()
        .filter(|thread| thread["isResolved"].as_bool() != Some(true))
        .count();
    Ok(open + usize::from(more_pages(threads)))
}

struct Run<'a> {
    fact: CheckFact,
    started: Option<&'a str>,
    completed: Option<&'a str>,
}

fn checks(contexts: &Value) -> Vec<CheckFact> {
    let runs: Vec<Run<'_>> = nodes(contexts)
        .iter()
        .map(|node| Run {
            fact: CheckFact {
                name: text(&node["name"])
                    .or_else(|| text(&node["context"]))
                    .unwrap_or("unnamed check")
                    .to_owned(),
                outcome: outcome(node),
                run: node["checkSuite"]["workflowRun"]["databaseId"].as_i64(),
            },
            started: text(&node["startedAt"]),
            completed: text(&node["completedAt"]),
        })
        .collect();
    let mut checks: Vec<CheckFact> = runs
        .iter()
        .map(|run| CheckFact {
            outcome: if run.fact.outcome == CheckOutcome::Failed && follows_a_lost_one(run, &runs) {
                CheckOutcome::NoVerdict
            } else {
                run.fact.outcome
            },
            ..run.fact.clone()
        })
        .collect();
    if more_pages(contexts) {
        checks.push(CheckFact {
            name: "more checks than could be read".to_owned(),
            outcome: CheckOutcome::Unknown,
            run: None,
        });
    }
    checks
}

/// The workflow runs of the commit that have not ended, and in place of their
/// checks the ended ones whose own checks do not say what went wrong: one that
/// needs an approval to start, or whose file is broken, says so only here.
///
/// The entries of installed apps without a run are left out. They stay queued
/// for good on commits the app has nothing to say about.
fn workflow_runs(suites: &Value, checks: &[CheckFact]) -> Result<(Vec<i64>, Vec<CheckFact>)> {
    let suites_read = suites["nodes"]
        .as_array()
        .context("GitHub left out the workflow runs")?;
    let mut open = Vec::new();
    let mut without_checks = Vec::new();
    for suite in suites_read {
        let run = &suite["workflowRun"];
        if run.is_null() {
            continue;
        }
        let id = run["databaseId"].as_i64().unwrap_or_default();
        let outcome = match outcome(suite) {
            CheckOutcome::Running => {
                open.push(id);
                continue;
            }
            CheckOutcome::Passed | CheckOutcome::Skipped => continue,
            _ if text(&suite["conclusion"]) == Some("STARTUP_FAILURE") => CheckOutcome::Failed,
            outcome => outcome,
        };
        let ended = text(&suite["status"]) == Some("COMPLETED");
        // A run that did not succeed although all its listed checks did has
        // lost something that is not on the list.
        let told_by_a_check = checks.iter().any(|check| {
            check.run == Some(id)
                && !matches!(check.outcome, CheckOutcome::Passed | CheckOutcome::Skipped)
        });
        let replaced = suites_read.iter().any(|other| {
            let other = &other["workflowRun"];
            other["databaseId"].as_i64() > Some(id)
                && other["event"] == run["event"]
                && other["workflow"]["databaseId"] == run["workflow"]["databaseId"]
        });
        if ended && (told_by_a_check || replaced) {
            continue;
        }
        without_checks.push(CheckFact {
            name: text(&run["workflow"]["name"])
                .unwrap_or("unnamed workflow")
                .to_owned(),
            outcome,
            run: Some(id),
        });
    }
    if more_pages(suites) {
        without_checks.push(CheckFact {
            name: "more workflow runs than could be read".to_owned(),
            outcome: CheckOutcome::Unknown,
            run: None,
        });
    }
    Ok((open, without_checks))
}

/// A check that sums up the others fails when one of them never ran. It began
/// only after that one had ended, in the same run, and is run again with it.
/// Were it at fault itself, it would fail again with nothing lost before it.
fn follows_a_lost_one(run: &Run<'_>, runs: &[Run<'_>]) -> bool {
    runs.iter().any(|other| {
        other.fact.outcome == CheckOutcome::NoVerdict
            && other.fact.run.is_some()
            && other.fact.run == run.fact.run
            // Both in GitHub's one format, which sorts by time.
            && matches!((other.completed, run.started), (Some(end), Some(start)) if end <= start)
    })
}

fn outcome(node: &Value) -> CheckOutcome {
    if let Some(state) = text(&node["state"]) {
        return match state {
            "SUCCESS" => CheckOutcome::Passed,
            "PENDING" | "EXPECTED" => CheckOutcome::Running,
            "FAILURE" | "ERROR" => CheckOutcome::Failed,
            _ => CheckOutcome::Unknown,
        };
    }
    match (text(&node["status"]), text(&node["conclusion"])) {
        (Some("COMPLETED"), Some(conclusion)) => match conclusion {
            "SUCCESS" => CheckOutcome::Passed,
            "SKIPPED" | "NEUTRAL" => CheckOutcome::Skipped,
            "FAILURE" | "TIMED_OUT" => CheckOutcome::Failed,
            // A job that no machine picked up is cancelled by GitHub.
            "CANCELLED" | "STALE" | "STARTUP_FAILURE" => CheckOutcome::NoVerdict,
            _ => CheckOutcome::Unknown,
        },
        (Some("QUEUED" | "IN_PROGRESS" | "PENDING" | "REQUESTED"), _) => CheckOutcome::Running,
        // Among them "WAITING": a person has to let the job go on.
        _ => CheckOutcome::Unknown,
    }
}

/// Each bot that has really reviewed something here is waited for. An
/// installed one that never answers, for example because its credits ran out,
/// has open entries on every commit and would be waited for in vain.
fn review_bot(repository: &Value, head: &str, in_time: bool) -> ReviewBot {
    let pr = &repository["pullRequest"];
    let mut expected = reviewing_bots(pr, None);
    for merged in nodes(&repository["pullRequests"]) {
        expected.extend(reviewing_bots(merged, None));
    }
    let done = reviewing_bots(pr, Some(head));
    if expected.is_empty() {
        ReviewBot::Absent
    } else if expected.is_subset(&done) {
        ReviewBot::Settled
    } else if in_time {
        ReviewBot::Waiting
    } else {
        ReviewBot::Late
    }
}

/// The bots that reviewed the pull request, at `head` if that is given. Some
/// leave a comment that links the commit instead of a review.
fn reviewing_bots<'a>(pr: &'a Value, head: Option<&str>) -> BTreeSet<&'a str> {
    let bot = |entry: &'a Value| {
        (text(&entry["author"]["__typename"]) == Some("Bot"))
            .then(|| text(&entry["author"]["login"]))
            .flatten()
    };
    let reviews = nodes(&pr["reviews"]).iter().filter(|review| match head {
        Some(head) => text(&review["commit"]["oid"]) == Some(head),
        // An approval without a word comes from a bot that only lets pull
        // requests through, and only the ones it is made for.
        None => text(&review["state"]) != Some("APPROVED") || text(&review["body"]).is_some(),
    });
    let comments = nodes(&pr["comments"]).iter().filter(|comment| {
        let body = text(&comment["body"]).unwrap_or_default();
        body.to_ascii_lowercase().contains("reviewed commit")
            && head.is_none_or(|head| body.contains(head))
    });
    reviews.chain(comments).filter_map(bot).collect()
}

fn nodes(connection: &Value) -> &[Value] {
    connection["nodes"].as_array().map_or(&[], Vec::as_slice)
}

fn more_pages(connection: &Value) -> bool {
    connection["pageInfo"]["hasNextPage"].as_bool() == Some(true)
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

fn latest(times: &[&Value]) -> Option<i64> {
    times
        .iter()
        .filter_map(|time| crate::chat_transcript::parse_rfc3339_ms(text(time)?))
        .filter_map(|ms| i64::try_from(ms / 1000).ok())
        .max()
}

#[cfg(test)]
mod tests;
