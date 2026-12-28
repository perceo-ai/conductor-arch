use serde_json::json;

use super::*;
use crate::ship::{next_step, BranchFacts, NeedsPerson, NextStep};

/// 2026-12-28T09:16:03Z, when the check that sums up the others began.
const NOW: i64 = 1_798_449_363;
const HEAD: &str = "a7ea2bc72da4b095b08859be7afee92f745c2f6d";

fn run(name: &str, conclusion: &str, started: &str, completed: &str) -> Value {
    json!({
        "__typename": "CheckRun", "name": name, "status": "COMPLETED", "conclusion": conclusion,
        "startedAt": started, "completedAt": completed,
        "checkSuite": { "workflowRun": { "databaseId": 52_258_161_862_i64 } }
    })
}

fn passed() -> Value {
    run(
        "build",
        "SUCCESS",
        "2026-12-28T08:37:04Z",
        "2026-12-28T08:40:00Z",
    )
}

/// GitHub's answer about an open pull request with these checks.
fn answer(checks: &[Value]) -> Value {
    json!({ "data": { "repository": {
        "pullRequest": {
            "state": "OPEN", "isDraft": false, "isInMergeQueue": false, "headRefOid": HEAD,
            "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": null,
            "updatedAt": "2026-12-28T08:36:50Z", "baseRefName": "main",
            "timelineItems": { "nodes": [] },
            "reviewThreads": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
            "commits": { "nodes": [{ "commit": {
                "oid": HEAD, "committedDate": "2026-12-28T08:30:00Z",
                "checkSuites": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
                "statusCheckRollup": { "contexts": {
                    "pageInfo": { "hasNextPage": false }, "nodes": checks } }
            } }] },
            "reviews": { "nodes": [] }, "comments": { "nodes": [] }
        },
        "pullRequests": { "nodes": [] }
    } } })
}

fn facts(answer: &Value) -> PullRequestFacts {
    parse_pull_request_facts(&answer.to_string(), None, NOW).unwrap()
}

fn step(answer: &Value) -> NextStep {
    let pr = facts(answer);
    next_step(&BranchFacts {
        head: pr.head.clone(),
        uncommitted: false,
        unpushed: false,
        has_changes: true,
        pull_request: Some(pr),
    })
}

fn pr(answer: &mut Value) -> &mut Value {
    &mut answer["data"]["repository"]["pullRequest"]
}

fn bot(body: &str) -> Value {
    json!({ "nodes": [{ "author": { "__typename": "Bot", "login": "reviewer" }, "body": body }] })
}

#[test]
fn a_green_pull_request_is_merged_at_the_commit_in_the_same_answer() {
    assert_eq!(
        step(&answer(&[passed()])),
        NextStep::Merge {
            head: HEAD.to_owned(),
            base: "main".to_owned(),
        }
    );
}

/// As GitHub answered when no Mac was free for half an hour.
#[test]
fn a_check_without_a_machine_is_run_again_with_the_one_that_sums_up() {
    let lost = run(
        "iOS",
        "CANCELLED",
        "2026-12-28T08:37:04Z",
        "2026-12-28T09:07:00Z",
    );
    let sum = run(
        "ci-gate",
        "FAILURE",
        "2026-12-28T09:16:03Z",
        "2026-12-28T09:16:06Z",
    );
    assert_eq!(
        step(&answer(&[passed(), lost.clone(), sum])),
        NextStep::RerunChecks {
            checks: vec!["iOS".to_owned(), "ci-gate".to_owned()],
            runs: vec![52_258_161_862],
        }
    );
    // A failure from before the lost check ended has a reason of its own.
    let own = run(
        "lint",
        "FAILURE",
        "2026-12-28T08:37:10Z",
        "2026-12-28T08:38:00Z",
    );
    assert_eq!(
        step(&answer(&[lost, own])),
        NextStep::FixChecks {
            checks: vec!["lint".to_owned()]
        }
    );
}

#[test]
fn a_failure_in_another_run_is_not_blamed_on_the_lost_check() {
    let lost = run(
        "iOS",
        "CANCELLED",
        "2026-12-28T08:37:04Z",
        "2026-12-28T09:07:00Z",
    );
    let mut other = run(
        "docs",
        "FAILURE",
        "2026-12-28T09:16:03Z",
        "2026-12-28T09:16:06Z",
    );
    other["checkSuite"]["workflowRun"]["databaseId"] = json!(7);
    assert_eq!(
        step(&answer(&[lost, other])),
        NextStep::FixChecks {
            checks: vec!["docs".to_owned()]
        }
    );
}

#[test]
fn a_status_and_a_waiting_check_are_read_too() {
    let mut waiting = passed();
    waiting["status"] = json!("QUEUED");
    waiting["conclusion"] = Value::Null;
    waiting["name"] = json!("mac");
    let status =
        |state: &str| json!({ "__typename": "StatusContext", "context": "deploy", "state": state });
    assert_eq!(
        step(&answer(&[waiting, status("PENDING")])),
        NextStep::WaitForChecks {
            checks: vec!["mac".to_owned(), "deploy".to_owned()]
        }
    );
    assert!(matches!(
        step(&answer(&[status("ERROR")])),
        NextStep::FixChecks { .. }
    ));
    assert!(matches!(
        step(&answer(&[status("NEW_WORD")])),
        NextStep::NeedsPerson {
            reason: NeedsPerson::UnknownCheck
        }
    ));
    let mut held = passed();
    held["status"] = json!("WAITING");
    held["conclusion"] = Value::Null;
    assert_eq!(step(&answer(&[held])), unknown_check());
}

fn unknown_check() -> NextStep {
    NextStep::NeedsPerson {
        reason: NeedsPerson::UnknownCheck,
    }
}

fn suite(run: i64, status: &str, conclusion: Option<&str>) -> Value {
    json!({ "status": status, "conclusion": conclusion, "workflowRun": {
        "databaseId": run, "event": "pull_request",
        "workflow": { "databaseId": 9, "name": "CI" } } })
}

/// One green check, and what GitHub says about the runs of the commit.
fn with_suites(suites: &[Value]) -> Value {
    let mut answer = answer(&[passed()]);
    pr(&mut answer)["commits"]["nodes"][0]["commit"]["checkSuites"]["nodes"] = json!(suites);
    answer
}

#[test]
fn a_run_that_goes_on_can_still_bring_more_checks() {
    const RUN: i64 = 52_258_161_862;
    for status in ["QUEUED", "IN_PROGRESS", "PENDING"] {
        assert_eq!(
            step(&with_suites(&[suite(RUN, status, None)])),
            NextStep::WaitForChecks { checks: vec![] }
        );
    }
    let ended = with_suites(&[suite(RUN, "COMPLETED", Some("SUCCESS"))]);
    assert!(matches!(step(&ended), NextStep::Merge { .. }));
    // An installed app with nothing to say stays queued for good.
    let app = json!({ "status": "QUEUED", "conclusion": null, "workflowRun": null });
    assert!(matches!(step(&with_suites(&[app])), NextStep::Merge { .. }));
}

#[test]
fn a_run_that_ended_without_any_check_is_not_overlooked() {
    let ended = |conclusion| step(&with_suites(&[suite(7, "COMPLETED", Some(conclusion))]));
    assert_eq!(ended("ACTION_REQUIRED"), unknown_check());
    for broken in ["STARTUP_FAILURE", "FAILURE"] {
        assert_eq!(
            ended(broken),
            NextStep::FixChecks {
                checks: vec!["CI".to_owned()]
            }
        );
    }
    assert_eq!(
        ended("CANCELLED"),
        NextStep::RerunChecks {
            checks: vec!["CI".to_owned()],
            runs: vec![7]
        }
    );
    assert!(matches!(ended("SKIPPED"), NextStep::Merge { .. }));
    assert_eq!(
        step(&with_suites(&[suite(7, "WAITING", None)])),
        unknown_check()
    );
    // Cancelled although its one listed check is green: something is missing.
    let own = |conclusion| with_suites(&[suite(52_258_161_862, "COMPLETED", Some(conclusion))]);
    assert_eq!(
        step(&own("CANCELLED")),
        NextStep::RerunChecks {
            checks: vec!["CI".to_owned()],
            runs: vec![52_258_161_862]
        }
    );
    assert!(matches!(step(&own("FAILURE")), NextStep::FixChecks { .. }));
    // A newer run of the same workflow has taken its place.
    let replaced = with_suites(&[
        suite(7, "COMPLETED", Some("CANCELLED")),
        suite(8, "COMPLETED", Some("SUCCESS")),
    ]);
    assert!(matches!(step(&replaced), NextStep::Merge { .. }));
}

#[test]
fn a_first_green_check_right_after_the_push_is_not_the_whole_list() {
    let green = answer(&[passed()]).to_string();
    let step = |now| {
        let pr = parse_pull_request_facts(&green, Some((HEAD, NOW)), now).unwrap();
        next_step(&BranchFacts {
            head: pr.head.clone(),
            uncommitted: false,
            unpushed: false,
            has_changes: true,
            pull_request: Some(pr),
        })
    };
    assert_eq!(step(NOW + 60), NextStep::WaitForChecks { checks: vec![] });
    assert!(matches!(step(NOW + 180), NextStep::Merge { .. }));
}

/// Marked ready, reopened or with another base: checks and reviewers that
/// left the pull request alone until then begin at that moment.
#[test]
fn the_wait_starts_again_with_an_event_that_starts_checks() {
    let mut marked = answer(&[passed()]);
    pr(&mut marked)["timelineItems"]["nodes"] = json!([{ "createdAt": "2026-12-28T09:16:03Z" }]);
    pr(&mut marked)["comments"] = bot("Last reviewed commit: https://x/commit/0000");
    for seen in [None, Some((HEAD, NOW - 9_000))] {
        let read = |now| parse_pull_request_facts(&marked.to_string(), seen, now).unwrap();
        assert_eq!(read(NOW).since, NOW);
        assert!(!read(NOW + 179).checks_listed);
        assert!(read(NOW + 180).checks_listed);
        assert_eq!(read(NOW + 599).review_bot, ReviewBot::Waiting);
        assert_eq!(read(NOW + 600).review_bot, ReviewBot::Late);
    }
    // A time noted later than the event stays.
    let later = parse_pull_request_facts(&marked.to_string(), Some((HEAD, NOW + 50)), NOW + 60);
    assert_eq!(later.unwrap().since, NOW + 50);
}

#[test]
fn an_empty_list_of_checks_is_believed_only_after_a_while() {
    let empty = answer(&[]).to_string();
    let listed = |since, now| {
        parse_pull_request_facts(&empty, since, now)
            .unwrap()
            .checks_listed
    };
    assert!(!listed(Some((HEAD, NOW)), NOW + 60));
    assert!(listed(Some((HEAD, NOW)), NOW + 180));
    // The time of an earlier commit says nothing about this one.
    assert!(!listed(Some(("older", NOW)), NOW + 9_000));
    // Without a time from the caller, the last change on GitHub counts.
    let changed = 1_798_447_010; // 08:36:50
    assert!(!listed(None, changed + 60));
    assert!(listed(None, changed + 180));
}

#[test]
fn what_did_not_fit_on_the_page_is_not_taken_for_settled() {
    let mut many = answer(&[passed()]);
    pr(&mut many)["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["pageInfo"]
        ["hasNextPage"] = json!(true);
    assert_eq!(step(&many), unknown_check());

    let mut runs = with_suites(&[]);
    pr(&mut runs)["commits"]["nodes"][0]["commit"]["checkSuites"]["pageInfo"]["hasNextPage"] =
        json!(true);
    assert_eq!(step(&runs), unknown_check());

    let mut talk = answer(&[passed()]);
    pr(&mut talk)["reviewThreads"]["pageInfo"]["hasNextPage"] = json!(true);
    assert_eq!(step(&talk), NextStep::AnswerReview { threads: 1 });
}

#[test]
fn only_open_threads_count() {
    let mut talk = answer(&[passed()]);
    pr(&mut talk)["reviewThreads"]["nodes"] =
        json!([{ "isResolved": true }, { "isResolved": false }]);
    assert_eq!(step(&talk), NextStep::AnswerReview { threads: 1 });
}

#[test]
fn the_reviewer_has_to_have_seen_the_final_commit() {
    let mut seen = answer(&[passed()]);
    pr(&mut seen)["comments"] = bot(&format!("Last reviewed commit: https://x/commit/{HEAD}"));
    assert_eq!(facts(&seen).review_bot, ReviewBot::Settled);

    let mut older = answer(&[passed()]);
    pr(&mut older)["comments"] = bot("Last reviewed commit: https://x/commit/0000");
    assert_eq!(facts(&older).review_bot, ReviewBot::Late);
    let read = |now| {
        parse_pull_request_facts(&older.to_string(), Some((HEAD, NOW)), now)
            .unwrap()
            .review_bot
    };
    assert_eq!(read(NOW + 599), ReviewBot::Waiting);
    assert_eq!(read(NOW + 600), ReviewBot::Late);

    let mut review = answer(&[passed()]);
    pr(&mut review)["reviews"] = json!({ "nodes": [
        { "author": { "__typename": "Bot", "login": "r" }, "commit": { "oid": HEAD } }] });
    assert_eq!(facts(&review).review_bot, ReviewBot::Settled);
}

fn review(login: &str, state: &str, body: &str, commit: &str) -> Value {
    json!({ "author": { "__typename": "Bot", "login": login }, "state": state, "body": body,
            "commit": { "oid": commit } })
}

#[test]
fn every_reviewer_that_works_here_has_to_have_seen_it() {
    let mut two = answer(&[passed()]);
    pr(&mut two)["reviews"]["nodes"] = json!([
        review("first", "COMMENTED", "Fine", HEAD),
        review("second", "COMMENTED", "Look at this", "older"),
    ]);
    assert_eq!(facts(&two).review_bot, ReviewBot::Late);
    pr(&mut two)["reviews"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(review("second", "APPROVED", "", HEAD));
    assert_eq!(facts(&two).review_bot, ReviewBot::Settled);

    // Known only from a merged pull request, and still missing here.
    two["data"]["repository"]["pullRequests"]["nodes"] = json!([
        { "reviews": { "nodes": [review("third", "COMMENTED", "Hm", "x")] }, "comments": { "nodes": [] } }]);
    assert_eq!(facts(&two).review_bot, ReviewBot::Late);
}

#[test]
fn a_bot_that_only_lets_pull_requests_through_is_no_reviewer() {
    let mut waved = answer(&[passed()]);
    waved["data"]["repository"]["pullRequests"]["nodes"] = json!([
        { "reviews": { "nodes": [review("automation", "APPROVED", "", "x")] }, "comments": { "nodes": [] } }]);
    assert_eq!(facts(&waved).review_bot, ReviewBot::Absent);
}

#[test]
fn a_reviewer_that_does_not_work_here_is_not_waited_for() {
    let mut paused = answer(&[passed()]);
    pr(&mut paused)["comments"] = bot("Your organization has run out of review credits.");
    assert_eq!(facts(&paused).review_bot, ReviewBot::Absent);

    // It reviewed one of the last merged ones, so it is expected here.
    let mut elsewhere = answer(&[passed()]);
    elsewhere["data"]["repository"]["pullRequests"] = json!({ "nodes": [
        { "reviews": { "nodes": [] }, "comments": bot("Last reviewed commit: https://x/commit/0000") }] });
    assert_eq!(facts(&elsewhere).review_bot, ReviewBot::Late);
}

#[test]
fn an_answer_that_mixes_commits_or_lacks_a_field_is_refused() {
    let mut mixed = answer(&[passed()]);
    pr(&mut mixed)["commits"]["nodes"][0]["commit"]["oid"] = json!("other");
    let mut unnamed = answer(&[passed()]);
    pr(&mut unnamed)["headRefOid"] = Value::Null;
    let mut no_threads = answer(&[passed()]);
    pr(&mut no_threads)["reviewThreads"] = Value::Null;
    let mut no_base = answer(&[passed()]);
    pr(&mut no_base)["baseRefName"] = Value::Null;
    let mut no_events = answer(&[passed()]);
    pr(&mut no_events)["timelineItems"] = Value::Null;
    let mut no_runs = answer(&[passed()]);
    pr(&mut no_runs)["commits"]["nodes"][0]["commit"]["checkSuites"] = Value::Null;
    for broken in [
        mixed,
        unnamed,
        no_threads,
        no_base,
        no_events,
        no_runs,
        json!({ "data": { "repository": null } }),
    ] {
        assert!(parse_pull_request_facts(&broken.to_string(), None, NOW).is_err());
    }
}
