use crate::check_failure::ActionsJob;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestCheckRun {
    pub name: String,
    pub status: String,
    pub detail: Option<String>,
}

impl PullRequestCheckRun {
    pub fn is_failure(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "fail" | "failed" | "failure" | "error" | "timed_out"
        )
    }

    /// Stopped before it had a verdict, by a person or by a newer run. It
    /// found nothing wrong, so it is no failure, but it is no pass either:
    /// a pull request that needs it is still waiting for it.
    pub fn is_cancelled(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "cancelled" | "canceled" | "cancel"
        )
    }

    pub fn is_pending(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "pending" | "queued" | "requested" | "waiting" | "in_progress" | "in progress"
        )
    }

    pub fn is_success(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "pass" | "passed" | "success" | "successful" | "completed"
        )
    }

    /// Ran to a verdict that neither blocks nor counts as a pass — GitHub
    /// greys these out and still lets the PR merge.
    pub fn is_skipped(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "skipped" | "neutral"
        )
    }
}

/// How a PR's check runs split at the last sync. `total` includes runs in a
/// vocabulary we do not recognise, so they still count against "X/Y passed".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestCheckCounts {
    pub total: i64,
    pub passed: i64,
    pub failed: i64,
    pub pending: i64,
    pub skipped: i64,
    /// Absent from counts stored before cancelled checks were told apart.
    #[serde(default)]
    pub cancelled: i64,
}

impl PullRequestCheckCounts {
    pub fn from_runs(checks: &[PullRequestCheckRun]) -> Self {
        let count = |pred: fn(&PullRequestCheckRun) -> bool| {
            checks.iter().filter(|check| pred(check)).count() as i64
        };
        Self {
            total: checks.len() as i64,
            passed: count(PullRequestCheckRun::is_success),
            failed: count(PullRequestCheckRun::is_failure),
            pending: count(PullRequestCheckRun::is_pending),
            skipped: count(PullRequestCheckRun::is_skipped),
            cancelled: count(PullRequestCheckRun::is_cancelled),
        }
    }

    /// "11/20 passed, 1 failed, 8 running" — skipped runs are left out of the
    /// denominator the way GitHub leaves them out of its own tally.
    pub fn label(&self) -> String {
        let ran = self.total - self.skipped;
        // "0/0 passed" says nothing; a skipped-only PR reads "2 skipped".
        let mut parts = Vec::new();
        if ran > 0 {
            parts.push(format!("{}/{} passed", self.passed, ran));
        }
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        if self.pending > 0 {
            parts.push(format!("{} running", self.pending));
        }
        if self.cancelled > 0 {
            parts.push(format!("{} cancelled", self.cancelled));
        }
        if self.skipped > 0 {
            parts.push(format!("{} skipped", self.skipped));
        }
        parts.join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestReviewEntry {
    pub author: String,
    pub state: String,
    pub body: Option<String>,
    pub submitted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestCommentEntry {
    pub author: String,
    pub body: String,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestDeployment {
    pub environment: String,
    pub status: String,
    pub url: Option<String>,
}

impl PullRequestDeployment {
    pub fn is_failure(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "fail" | "failed" | "failure" | "error" | "inactive" | "cancelled" | "timed_out"
        )
    }

    pub fn is_pending(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "pending" | "queued" | "requested" | "waiting" | "in_progress" | "in progress"
        )
    }

    pub fn is_success(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "pass" | "passed" | "success" | "successful" | "active"
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestThreadComment {
    pub author: String,
    pub body: String,
    pub url: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestReviewThread {
    pub id: Option<String>,
    pub path: Option<String>,
    pub line: Option<i64>,
    pub resolved: bool,
    pub comments: Vec<PullRequestThreadComment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestReadiness {
    pub state: Option<String>,
    pub is_draft: Option<bool>,
    pub merge_state_status: Option<String>,
    pub mergeable: Option<String>,
    pub review_decision: Option<String>,
    pub latest_reviews: Vec<PullRequestReviewEntry>,
    pub comments: Vec<PullRequestCommentEntry>,
    pub review_threads: Vec<PullRequestReviewThread>,
    pub checks: Vec<PullRequestCheckRun>,
    pub deployments: Vec<PullRequestDeployment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubNumberedChoice {
    pub number: u64,
    pub state: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitHubDeploymentEntry {
    pub(crate) id: i64,
    pub(crate) environment: String,
    pub(crate) status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitHubDeploymentStatus {
    pub(crate) state: String,
    pub(crate) url: Option<String>,
}

pub(crate) fn extract_pull_request_url(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with("https://"))
        .map(str::to_owned)
}

pub(crate) fn parse_pull_request_number(url: &str) -> Option<i64> {
    url.trim_end_matches('/')
        .rsplit('/')
        .next()
        .and_then(|segment| segment.parse::<i64>().ok())
}

pub fn parse_github_numbered_stateful_choices(raw: &str) -> Vec<GitHubNumberedChoice> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let number = parts.next()?.trim().parse().ok()?;
            let state = parts.next()?.trim().to_owned();
            let title = parts.next()?.trim().to_owned();
            Some(GitHubNumberedChoice {
                number,
                state,
                title,
            })
        })
        .collect()
}

pub(crate) fn parse_pull_request_check_runs(output: &str) -> Vec<PullRequestCheckRun> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let parts = line.split('\t').map(str::trim).collect::<Vec<_>>();
            if parts.len() >= 2 {
                return Some(PullRequestCheckRun {
                    name: parts[0].to_owned(),
                    status: parts[1].to_owned(),
                    detail: parts
                        .iter()
                        .skip(2)
                        .rev()
                        .find(|part| !part.is_empty())
                        .map(|part| (*part).to_owned()),
                });
            }
            let lower = line.to_ascii_lowercase();
            let status = [
                "fail",
                "failed",
                "failure",
                "error",
                "cancelled",
                "timed_out",
                "pass",
                "pending",
            ]
            .iter()
            .find(|status| lower.contains(**status))?;
            Some(PullRequestCheckRun {
                name: line.to_owned(),
                status: (*status).to_owned(),
                detail: None,
            })
        })
        .collect()
}

pub(crate) fn parse_pull_request_readiness(output: &str) -> Result<PullRequestReadiness> {
    let value: Value = serde_json::from_str(output).context("parse gh pull request JSON")?;
    let latest_reviews = value
        .get("latestReviews")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_pull_request_review_entry)
        .collect();
    let comments = value
        .get("comments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_pull_request_comment_entry)
        .collect();
    let mut checks = Vec::new();
    let mut deployments = Vec::new();
    for item in current_rollup_items(value.get("statusCheckRollup")) {
        if is_deployment_rollup_item(item) {
            if let Some(deployment) = parse_pull_request_deployment(item) {
                deployments.push(deployment);
            }
        } else if let Some(check) = parse_pull_request_rollup_check(item) {
            checks.push(check);
        }
    }
    Ok(PullRequestReadiness {
        state: json_string(&value, "state"),
        is_draft: value.get("isDraft").and_then(Value::as_bool),
        merge_state_status: json_string(&value, "mergeStateStatus"),
        mergeable: json_string(&value, "mergeable"),
        review_decision: json_string(&value, "reviewDecision"),
        latest_reviews,
        comments,
        review_threads: Vec::new(),
        checks,
        deployments,
    })
}

/// Collapse a PR's check runs to one word: `failing` beats `pending` beats
/// `passing`; no checks at all is `None` (unknown, not passing — a repo with
/// no CI configured must not render as green).
/// Skipped and neutral runs do not block (GitHub merges past them), but a PR
/// whose every run was skipped has not passed anything either.
pub(crate) fn summarize_check_runs(checks: &[PullRequestCheckRun]) -> Option<String> {
    if checks.is_empty() {
        return None;
    }
    if checks.iter().any(PullRequestCheckRun::is_failure) {
        return Some("failing".to_owned());
    }
    if checks.iter().any(PullRequestCheckRun::is_pending) {
        return Some("pending".to_owned());
    }
    if checks.iter().any(PullRequestCheckRun::is_success)
        && checks
            .iter()
            .all(|check| check.is_success() || check.is_skipped())
    {
        return Some("passing".to_owned());
    }
    None
}

/// The entries of a status rollup, without the cancelled ones that ran again.
/// Pushing twice cancels the first run of a workflow and starts another; both
/// are in the rollup, and only the second says anything about the branch. The
/// other way round, a pass from before says nothing about the run that was
/// cancelled, so that one stays; and so it does when the order is unknown.
fn current_rollup_items(rollup: Option<&Value>) -> Vec<&Value> {
    let which = |item: &Value| (json_string(item, "workflowName"), json_string(item, "name"));
    let cancelled = |item: &Value| {
        parse_pull_request_rollup_check(item).is_some_and(|check| check.is_cancelled())
    };
    // GitHub numbers jobs and runs in the order they are made. A run that is
    // started again keeps its number and gets new jobs, so jobs go first.
    // Start times would mislead: a job cancelled in the queue may have none.
    let order = |item: &Value| ActionsJob::from_url(&json_string(item, "detailsUrl")?);
    let later = |one: &Value, other: &Value| match (order(one), order(other)) {
        (Some(one), Some(other)) => match (one.job, other.job) {
            (Some(one), Some(other)) => one > other,
            _ => one.run > other.run,
        },
        _ => false,
    };
    let items: Vec<&Value> = json_array_or_nodes(rollup).into_iter().collect();
    items
        .iter()
        .copied()
        .filter(|item| {
            let ran_again = || {
                items.iter().any(|other| {
                    which(other) == which(item) && !cancelled(other) && later(other, item)
                })
            };
            !cancelled(item) || !ran_again()
        })
        .collect()
}

/// `gh pr view --json state,statusCheckRollup` → (state, rollup summary,
/// per-outcome counts). Fetched in one call so the PR chip's state and its
/// checks can never disagree about which snapshot they came from. Counts are
/// `None` when the PR reports no checks at all.
pub(crate) fn parse_pull_request_state_and_checks(
    output: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<PullRequestCheckCounts>,
) {
    let Ok(value) = serde_json::from_str::<Value>(output) else {
        return (None, None, None);
    };
    let state = json_string(&value, "state").map(|state| state.to_ascii_lowercase());
    let checks = current_rollup_items(value.get("statusCheckRollup"))
        .into_iter()
        .filter(|item| !is_deployment_rollup_item(item))
        .filter_map(parse_pull_request_rollup_check)
        .collect::<Vec<_>>();
    let counts = (!checks.is_empty()).then(|| PullRequestCheckCounts::from_runs(&checks));
    (state, summarize_check_runs(&checks), counts)
}

pub(crate) fn parse_pull_request_review_threads(
    output: &str,
) -> Result<Vec<PullRequestReviewThread>> {
    let value: Value = serde_json::from_str(output).context("parse GitHub review thread JSON")?;
    let threads = value
        .get("data")
        .and_then(|data| data.get("node"))
        .and_then(|node| node.get("reviewThreads"))
        .and_then(|review_threads| review_threads.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_pull_request_review_thread)
        .collect();
    Ok(threads)
}

pub(crate) fn parse_pull_request_review_thread_mutation(
    output: &str,
    mutation_name: &str,
) -> Result<PullRequestReviewThread> {
    let value: Value = serde_json::from_str(output).context("parse GitHub review thread JSON")?;
    let thread = value
        .get("data")
        .and_then(|data| data.get(mutation_name))
        .and_then(|mutation| mutation.get("thread"))
        .and_then(parse_pull_request_review_thread)
        .with_context(|| format!("parse GitHub {mutation_name} response"))?;
    Ok(thread)
}

fn parse_pull_request_review_thread(value: &Value) -> Option<PullRequestReviewThread> {
    let comments = value
        .get("comments")
        .and_then(|comments| comments.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_pull_request_thread_comment)
        .collect();
    Some(PullRequestReviewThread {
        id: json_string(value, "id"),
        path: json_string(value, "path"),
        line: json_i64(value, "line").or_else(|| json_i64(value, "startLine")),
        resolved: value
            .get("isResolved")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        comments,
    })
}

fn parse_pull_request_thread_comment(value: &Value) -> Option<PullRequestThreadComment> {
    Some(PullRequestThreadComment {
        author: json_author_login(value).unwrap_or_else(|| "unknown".to_owned()),
        body: json_string(value, "body")?,
        url: json_string(value, "url"),
        created_at: json_string(value, "createdAt"),
    })
}

fn parse_pull_request_review_entry(value: &Value) -> Option<PullRequestReviewEntry> {
    Some(PullRequestReviewEntry {
        author: json_author_login(value).unwrap_or_else(|| "unknown".to_owned()),
        state: json_string(value, "state")?,
        body: json_string(value, "body"),
        submitted_at: json_string(value, "submittedAt"),
    })
}

fn parse_pull_request_comment_entry(value: &Value) -> Option<PullRequestCommentEntry> {
    Some(PullRequestCommentEntry {
        author: json_author_login(value).unwrap_or_else(|| "unknown".to_owned()),
        body: json_string(value, "body")?,
        created_at: json_string(value, "createdAt"),
    })
}

fn parse_pull_request_rollup_check(value: &Value) -> Option<PullRequestCheckRun> {
    let name = json_string(value, "name")
        .or_else(|| json_string(value, "context"))
        .or_else(|| json_string(value, "workflowName"))?;
    let status = json_string(value, "conclusion")
        .or_else(|| json_string(value, "state"))
        .or_else(|| json_string(value, "status"))
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    Some(PullRequestCheckRun {
        name,
        status,
        detail: json_string(value, "detailsUrl")
            .or_else(|| json_string(value, "targetUrl"))
            .or_else(|| json_string(value, "url")),
    })
}

pub(crate) fn parse_github_commit_status_checks(output: &str) -> Result<Vec<PullRequestCheckRun>> {
    let value: Value = serde_json::from_str(output).context("parse GitHub commit status JSON")?;
    Ok(value
        .get("statuses")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_github_commit_status_check)
        .collect())
}

fn parse_github_commit_status_check(value: &Value) -> Option<PullRequestCheckRun> {
    Some(PullRequestCheckRun {
        name: json_string(value, "context")
            .or_else(|| json_string(value, "name"))
            .unwrap_or_else(|| "status".to_owned()),
        status: json_string(value, "state")
            .or_else(|| json_string(value, "status"))
            .unwrap_or_else(|| "UNKNOWN".to_owned()),
        detail: json_string(value, "target_url").or_else(|| json_string(value, "url")),
    })
}

fn parse_pull_request_deployment(value: &Value) -> Option<PullRequestDeployment> {
    let status = value
        .get("latestStatus")
        .and_then(|latest| json_string(latest, "state"))
        .or_else(|| json_nested_string(value, "status", "state"))
        .or_else(|| json_string(value, "conclusion"))
        .or_else(|| json_string(value, "state"))
        .or_else(|| json_string(value, "status"))
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    Some(PullRequestDeployment {
        environment: json_string(value, "environment")
            .or_else(|| json_nested_string(value, "environment", "name"))
            .or_else(|| json_string(value, "name"))
            .unwrap_or_else(|| "deployment".to_owned()),
        status,
        url: json_string(value, "url")
            .or_else(|| json_string(value, "latestEnvironmentUrl"))
            .or_else(|| json_string(value, "targetUrl"))
            .or_else(|| json_nested_string(value, "latestStatus", "environmentUrl"))
            .or_else(|| json_nested_string(value, "latestStatus", "logUrl"))
            .or_else(|| json_nested_string(value, "status", "targetUrl")),
    })
}

pub(crate) fn parse_github_deployment_entries(output: &str) -> Result<Vec<GitHubDeploymentEntry>> {
    let value: Value = serde_json::from_str(output).context("parse GitHub deployment JSON")?;
    Ok(value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_github_deployment_entry)
        .collect())
}

fn parse_github_deployment_entry(value: &Value) -> Option<GitHubDeploymentEntry> {
    Some(GitHubDeploymentEntry {
        id: json_i64(value, "id")?,
        environment: json_string(value, "environment")
            .or_else(|| json_nested_string(value, "environment", "name"))
            .unwrap_or_else(|| "deployment".to_owned()),
        status: json_string(value, "state").or_else(|| json_string(value, "status")),
    })
}

pub(crate) fn parse_github_deployment_latest_status(
    output: &str,
) -> Result<Option<GitHubDeploymentStatus>> {
    let value: Value =
        serde_json::from_str(output).context("parse GitHub deployment status JSON")?;
    Ok(value
        .as_array()
        .into_iter()
        .flatten()
        .find_map(parse_github_deployment_status))
}

fn parse_github_deployment_status(value: &Value) -> Option<GitHubDeploymentStatus> {
    Some(GitHubDeploymentStatus {
        state: json_string(value, "state")?,
        url: json_string(value, "environment_url")
            .or_else(|| json_string(value, "log_url"))
            .or_else(|| json_string(value, "target_url")),
    })
}

fn is_deployment_rollup_item(value: &Value) -> bool {
    json_string(value, "__typename")
        .map(|name| name.eq_ignore_ascii_case("deployment"))
        .unwrap_or(false)
        || value.get("environment").is_some()
}

pub(crate) fn append_unique_checks(
    checks: &mut Vec<PullRequestCheckRun>,
    additional: Vec<PullRequestCheckRun>,
) {
    for check in additional {
        if !checks.iter().any(|existing| {
            existing.name.eq_ignore_ascii_case(&check.name)
                && existing.status.eq_ignore_ascii_case(&check.status)
                && normalized_optional_url(existing.detail.as_deref())
                    == normalized_optional_url(check.detail.as_deref())
        }) {
            checks.push(check);
        }
    }
}

pub(crate) fn append_unique_deployments(
    deployments: &mut Vec<PullRequestDeployment>,
    additional: Vec<PullRequestDeployment>,
) {
    for deployment in additional {
        if !deployments.iter().any(|existing| {
            existing.environment == deployment.environment
                && existing.status == deployment.status
                && existing.url == deployment.url
        }) {
            deployments.push(deployment);
        }
    }
}

fn json_author_login(value: &Value) -> Option<String> {
    value
        .get("author")
        .and_then(|author| json_string(author, "login"))
}

fn normalized_optional_url(value: Option<&str>) -> Option<String> {
    value.map(|url| url.trim_end_matches('/').to_owned())
}

fn json_string(value: &Value, field: &str) -> Option<String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn json_nested_string(value: &Value, parent: &str, field: &str) -> Option<String> {
    value
        .get(parent)
        .and_then(|nested| json_string(nested, field))
}

fn json_array_or_nodes(value: Option<&Value>) -> Vec<&Value> {
    if let Some(items) = value.and_then(Value::as_array) {
        return items.iter().collect();
    }
    if let Some(items) = value
        .and_then(|item| item.get("nodes"))
        .and_then(Value::as_array)
    {
        return items.iter().collect();
    }
    if let Some(items) = value
        .and_then(|item| item.get("contexts"))
        .and_then(|contexts| contexts.get("nodes"))
        .and_then(Value::as_array)
    {
        return items.iter().collect();
    }
    Vec::new()
}

fn json_i64(value: &Value, field: &str) -> Option<i64> {
    value.get(field).and_then(Value::as_i64)
}

pub(crate) fn json_root_string(input: &str, field: &str) -> Result<Option<String>> {
    let value: Value = serde_json::from_str(input).context("parse JSON")?;
    Ok(json_string(&value, field))
}

pub(crate) fn format_pull_request_checks_agent_prompt(
    name: &str,
    checks: &[PullRequestCheckRun],
) -> String {
    let failures = checks
        .iter()
        .filter(|check| check.is_failure())
        .collect::<Vec<_>>();
    let mut prompt = format!("Fix these failing PR checks for workspace {name}.\n");
    if failures.is_empty() {
        prompt.push_str("No failing PR checks.\n");
        return prompt;
    }
    prompt.push_str("Make the smallest safe changes, then run relevant tests.\n\n");
    for check in failures {
        match check.detail.as_deref() {
            Some(detail) => prompt.push_str(&format!(
                "- {}: {} - {}\n",
                check.name, check.status, detail
            )),
            None => prompt.push_str(&format!("- {}: {}\n", check.name, check.status)),
        }
    }
    prompt
}

pub(crate) fn format_pull_request_review_agent_prompt(name: &str, review_state: &str) -> String {
    let mut prompt = format!("Address this GitHub PR review/comment state for workspace {name}.\n");
    let review_state = review_state.trim();
    if review_state.is_empty() {
        prompt.push_str("No GitHub PR review/comment output.\n");
        return prompt;
    }
    prompt.push_str("Make the smallest safe changes, then run relevant tests.\n\n");
    prompt.push_str(review_state);
    prompt.push('\n');
    prompt
}

pub(crate) fn format_pull_request_readiness(
    name: &str,
    readiness: &PullRequestReadiness,
) -> String {
    let mut out = format!("PR readiness for workspace {name}.\n");
    if let Some(state) = readiness.state.as_deref() {
        out.push_str(&format!("State: {state}\n"));
    }
    if readiness.is_draft.unwrap_or(false) {
        out.push_str("Draft: true\n");
    }
    if let Some(merge_state) = readiness.merge_state_status.as_deref() {
        out.push_str(&format!("Merge state: {merge_state}\n"));
    }
    if let Some(mergeable) = readiness.mergeable.as_deref() {
        out.push_str(&format!("Mergeable: {mergeable}\n"));
    }
    out.push_str(&format!(
        "Review decision: {}\n",
        readiness.review_decision.as_deref().unwrap_or("UNKNOWN")
    ));
    append_rollup_entries(&mut out, readiness);
    append_attention_entries(&mut out, readiness);
    append_review_entries(&mut out, &readiness.latest_reviews);
    append_comment_entries(&mut out, &readiness.comments);
    append_review_thread_entries(&mut out, &readiness.review_threads);
    append_check_entries(&mut out, &readiness.checks);
    append_deployment_entries(&mut out, &readiness.deployments);
    out
}

pub(crate) fn format_pull_request_readiness_agent_prompt(
    name: &str,
    readiness: &PullRequestReadiness,
) -> String {
    let mut prompt = format!("Address this PR readiness state for workspace {name}.\n");
    prompt.push_str("Prioritize failing checks, failed deployments, and requested changes. Make the smallest safe changes, then run relevant tests.\n\n");
    prompt.push_str(&format_pull_request_readiness(name, readiness));
    prompt
}

fn append_rollup_entries(out: &mut String, readiness: &PullRequestReadiness) {
    let unresolved_threads = readiness
        .review_threads
        .iter()
        .filter(|thread| !thread.resolved)
        .count();
    let check_counts = gate_counts(
        readiness.checks.iter(),
        PullRequestCheckRun::is_success,
        PullRequestCheckRun::is_failure,
        PullRequestCheckRun::is_pending,
    );
    let deployment_counts = gate_counts(
        readiness.deployments.iter(),
        PullRequestDeployment::is_success,
        PullRequestDeployment::is_failure,
        PullRequestDeployment::is_pending,
    );

    out.push_str("\nRollup:\n");
    out.push_str(&format!(
        "- Reviews: {} latest, {} top-level {}\n",
        readiness.latest_reviews.len(),
        readiness.comments.len(),
        plural(readiness.comments.len(), "comment", "comments")
    ));
    out.push_str(&format!(
        "- Review threads: {} unresolved / {} total\n",
        unresolved_threads,
        readiness.review_threads.len()
    ));
    out.push_str(&format!(
        "- Checks: {} passing, {} failing, {} pending, {} other\n",
        check_counts.passing, check_counts.failing, check_counts.pending, check_counts.other
    ));
    out.push_str(&format!(
        "- Deployments: {} passing, {} failing, {} pending, {} other\n",
        deployment_counts.passing,
        deployment_counts.failing,
        deployment_counts.pending,
        deployment_counts.other
    ));
}

#[derive(Debug, Default, PartialEq, Eq)]
struct GateCounts {
    passing: usize,
    failing: usize,
    pending: usize,
    other: usize,
}

fn gate_counts<'a, T: 'a>(
    items: impl Iterator<Item = &'a T>,
    is_success: impl Fn(&T) -> bool,
    is_failure: impl Fn(&T) -> bool,
    is_pending: impl Fn(&T) -> bool,
) -> GateCounts {
    let mut counts = GateCounts::default();
    for item in items {
        if is_failure(item) {
            counts.failing += 1;
        } else if is_pending(item) {
            counts.pending += 1;
        } else if is_success(item) {
            counts.passing += 1;
        } else {
            counts.other += 1;
        }
    }
    counts
}

fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        singular.to_owned()
    } else {
        plural.to_owned()
    }
}

fn append_attention_entries(out: &mut String, readiness: &PullRequestReadiness) {
    let mut lines = Vec::new();
    if readiness.is_draft.unwrap_or(false) {
        lines.push("- Draft pull request".to_owned());
    }
    if matches!(
        readiness
            .review_decision
            .as_deref()
            .map(|decision| decision.to_ascii_uppercase())
            .as_deref(),
        Some("CHANGES_REQUESTED" | "REVIEW_REQUIRED")
    ) {
        lines.push(format!(
            "- Review decision: {}",
            readiness.review_decision.as_deref().unwrap_or("UNKNOWN")
        ));
    }
    for thread in readiness
        .review_threads
        .iter()
        .filter(|thread| !thread.resolved)
    {
        let id = thread.id.as_deref().unwrap_or("unknown thread");
        lines.push(format!(
            "- Unresolved review thread {id} at {}",
            review_thread_location(thread)
        ));
    }
    for check in readiness.checks.iter().filter(|check| check.is_failure()) {
        lines.push(format_gate_attention(
            "Failing check",
            &check.name,
            &check.status,
            check.detail.as_deref(),
        ));
    }
    for check in readiness.checks.iter().filter(|check| check.is_cancelled()) {
        lines.push(format_gate_attention(
            "Cancelled check",
            &check.name,
            &check.status,
            check.detail.as_deref(),
        ));
    }
    for check in readiness.checks.iter().filter(|check| check.is_pending()) {
        lines.push(format_gate_attention(
            "Pending check",
            &check.name,
            &check.status,
            check.detail.as_deref(),
        ));
    }
    for deployment in readiness
        .deployments
        .iter()
        .filter(|deployment| deployment.is_failure())
    {
        lines.push(format_gate_attention(
            "Failing deployment",
            &deployment.environment,
            &deployment.status,
            deployment.url.as_deref(),
        ));
    }
    for deployment in readiness
        .deployments
        .iter()
        .filter(|deployment| deployment.is_pending())
    {
        lines.push(format_gate_attention(
            "Pending deployment",
            &deployment.environment,
            &deployment.status,
            deployment.url.as_deref(),
        ));
    }

    out.push_str("\nAttention needed:\n");
    if lines.is_empty() {
        out.push_str("- none\n");
    } else {
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
}

fn append_review_entries(out: &mut String, reviews: &[PullRequestReviewEntry]) {
    out.push_str("\nLatest reviews:\n");
    if reviews.is_empty() {
        out.push_str("- none\n");
        return;
    }
    for review in reviews {
        match review.body.as_deref() {
            Some(body) => out.push_str(&format!(
                "- {}: {} - {}\n",
                review.author, review.state, body
            )),
            None => out.push_str(&format!("- {}: {}\n", review.author, review.state)),
        }
    }
}

fn append_comment_entries(out: &mut String, comments: &[PullRequestCommentEntry]) {
    out.push_str("\nComments:\n");
    if comments.is_empty() {
        out.push_str("- none\n");
        return;
    }
    for comment in comments {
        out.push_str(&format!("- {}: {}\n", comment.author, comment.body));
    }
}

fn review_thread_location(thread: &PullRequestReviewThread) -> String {
    match (thread.path.as_deref(), thread.line) {
        (Some(path), Some(line)) => format!("{path}:{line}"),
        (Some(path), None) => path.to_owned(),
        (None, Some(line)) => format!("line {line}"),
        (None, None) => "unknown location".to_owned(),
    }
}

fn format_gate_attention(prefix: &str, name: &str, status: &str, detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("- {prefix} {name}: {status} - {detail}"),
        None => format!("- {prefix} {name}: {status}"),
    }
}

fn append_review_thread_entries(out: &mut String, threads: &[PullRequestReviewThread]) {
    out.push_str("\nReview threads:\n");
    if threads.is_empty() {
        out.push_str("- none\n");
        return;
    }
    for thread in threads {
        let location = review_thread_location(thread);
        let state = if thread.resolved {
            "resolved"
        } else {
            "unresolved"
        };
        match thread.id.as_deref() {
            Some(id) => out.push_str(&format!("- {location} ({state}, {id})\n")),
            None => out.push_str(&format!("- {location} ({state})\n")),
        }
        if thread.comments.is_empty() {
            out.push_str("  - no comments\n");
        }
        for comment in &thread.comments {
            match comment.url.as_deref() {
                Some(url) => out.push_str(&format!(
                    "  - {}: {} - {}\n",
                    comment.author, comment.body, url
                )),
                None => out.push_str(&format!("  - {}: {}\n", comment.author, comment.body)),
            }
        }
    }
}

fn append_check_entries(out: &mut String, checks: &[PullRequestCheckRun]) {
    out.push_str("\nChecks:\n");
    if checks.is_empty() {
        out.push_str("- none\n");
        return;
    }
    for check in checks {
        match check.detail.as_deref() {
            Some(detail) => out.push_str(&format!(
                "- {}: {} - {}\n",
                check.name, check.status, detail
            )),
            None => out.push_str(&format!("- {}: {}\n", check.name, check.status)),
        }
    }
}

fn append_deployment_entries(out: &mut String, deployments: &[PullRequestDeployment]) {
    out.push_str("\nDeployments:\n");
    if deployments.is_empty() {
        out.push_str("- none\n");
        return;
    }
    for deployment in deployments {
        match deployment.url.as_deref() {
            Some(url) => out.push_str(&format!(
                "- {}: {} - {}\n",
                deployment.environment, deployment.status, url
            )),
            None => out.push_str(&format!(
                "- {}: {}\n",
                deployment.environment, deployment.status
            )),
        }
    }
}

pub(crate) fn extract_json_string_field(json: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let field_start = json.find(&needle)? + needle.len();
    let after_colon = json[field_start..].trim_start();
    let after_colon = after_colon.strip_prefix(':')?.trim_start();
    let after_quote = after_colon.strip_prefix('"')?;
    let end = after_quote.find('"')?;
    Some(after_quote[..end].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readiness() -> PullRequestReadiness {
        PullRequestReadiness {
            state: Some("OPEN".to_owned()),
            is_draft: None,
            merge_state_status: None,
            mergeable: None,
            review_decision: None,
            latest_reviews: Vec::new(),
            comments: Vec::new(),
            review_threads: Vec::new(),
            checks: Vec::new(),
            deployments: Vec::new(),
        }
    }

    fn run(status: &str) -> PullRequestCheckRun {
        PullRequestCheckRun {
            name: "check".to_owned(),
            status: status.to_owned(),
            detail: None,
        }
    }

    #[test]
    fn summarize_check_runs_ranks_failure_over_pending_over_passing() {
        assert_eq!(summarize_check_runs(&[]), None);
        assert_eq!(
            summarize_check_runs(&[run("SUCCESS"), run("SUCCESS")]).as_deref(),
            Some("passing")
        );
        assert_eq!(
            summarize_check_runs(&[run("SUCCESS"), run("IN_PROGRESS")]).as_deref(),
            Some("pending")
        );
        assert_eq!(
            summarize_check_runs(&[run("SUCCESS"), run("IN_PROGRESS"), run("FAILURE")]).as_deref(),
            Some("failing")
        );
        // Skipped and neutral jobs do not block a merge on GitHub, so they
        // must not drag an otherwise green PR down to "unknown".
        assert_eq!(
            summarize_check_runs(&[run("SUCCESS"), run("SKIPPED"), run("NEUTRAL")]).as_deref(),
            Some("passing")
        );
        // ...but nothing ran at all is not a pass.
        assert_eq!(summarize_check_runs(&[run("SKIPPED")]), None);
        // A status outside the known vocabulary must not read as green.
        assert_eq!(summarize_check_runs(&[run("SUCCESS"), run("STALE")]), None);
    }

    #[test]
    fn a_cancelled_check_is_neither_a_failure_nor_a_pass() {
        for status in ["CANCELLED", "canceled", "cancel"] {
            assert!(run(status).is_cancelled(), "{status}");
            assert!(!run(status).is_failure(), "{status}");
        }
        assert_eq!(
            summarize_check_runs(&[run("SUCCESS"), run("CANCELLED")]),
            None
        );
        assert_eq!(
            summarize_check_runs(&[run("CANCELLED"), run("FAILURE")]).as_deref(),
            Some("failing")
        );
        let counts = PullRequestCheckCounts::from_runs(&[run("SUCCESS"), run("CANCELLED")]);
        assert_eq!((counts.failed, counts.cancelled), (0, 1));
        assert_eq!(counts.label(), "1/2 passed, 1 cancelled");
        // Counts stored by an older build.
        let old = r#"{"total":1,"passed":1,"failed":0,"pending":0,"skipped":0}"#;
        let old: PullRequestCheckCounts = serde_json::from_str(old).unwrap();
        assert_eq!(old.cancelled, 0);
    }

    /// A rollup of one "unit" job per entry: workflow, conclusion, run, job.
    fn rollup(jobs: &[(&str, &str, u64, u64)]) -> String {
        let checks: Vec<Value> = jobs
            .iter()
            .map(|(workflow, conclusion, run, job)| {
                serde_json::json!({
                    "workflowName": workflow, "name": "unit",
                    "status": "COMPLETED", "conclusion": conclusion,
                    "detailsUrl": format!("https://github.com/o/r/actions/runs/{run}/job/{job}"),
                })
            })
            .collect();
        serde_json::json!({ "state": "OPEN", "statusCheckRollup": checks }).to_string()
    }

    fn summary(rollup: &str) -> (Option<String>, i64) {
        let (_, checks, counts) = parse_pull_request_state_and_checks(rollup);
        (checks, counts.map_or(0, |counts| counts.cancelled))
    }

    #[test]
    fn a_cancelled_check_that_ran_again_is_left_out() {
        let passing = (Some("passing".to_owned()), 0);
        let again = rollup(&[("CI", "CANCELLED", 5, 50), ("CI", "SUCCESS", 6, 60)]);
        assert_eq!(summary(&again), passing);
        let checks = parse_pull_request_readiness(&again).unwrap().checks;
        assert_eq!(checks.len(), 1);
        // The same run, started again: a new job under the old number.
        let restarted = rollup(&[("CI", "SUCCESS", 5, 61), ("CI", "CANCELLED", 5, 50)]);
        assert_eq!(summary(&restarted), passing);
        // Another workflow's job of the same name is another check.
        let other = rollup(&[("CI", "CANCELLED", 5, 50), ("Nightly", "SUCCESS", 6, 60)]);
        assert_eq!(summary(&other), (None, 1));
    }

    #[test]
    fn an_older_pass_does_not_hide_a_check_cancelled_later() {
        for jobs in [
            [("CI", "SUCCESS", 5, 50), ("CI", "CANCELLED", 6, 60)],
            [("CI", "CANCELLED", 6, 60), ("CI", "SUCCESS", 5, 50)],
        ] {
            let rollup = rollup(&jobs);
            assert_eq!(summary(&rollup), (None, 1));
            let checks = parse_pull_request_readiness(&rollup).unwrap().checks;
            assert!(checks.iter().any(PullRequestCheckRun::is_cancelled));
        }
    }

    #[test]
    fn a_cancelled_check_stays_when_the_order_is_unknown() {
        let no_links = r#"{"state":"OPEN","statusCheckRollup":[
            {"workflowName":"CI","name":"unit","conclusion":"CANCELLED"},
            {"workflowName":"CI","name":"unit","conclusion":"SUCCESS"}
        ]}"#;
        assert_eq!(summary(no_links), (None, 1));
    }

    #[test]
    fn check_counts_label_reads_like_the_github_tally() {
        let counts = PullRequestCheckCounts::from_runs(&[
            run("SUCCESS"),
            run("SUCCESS"),
            run("FAILURE"),
            run("IN_PROGRESS"),
            run("SKIPPED"),
            run("STALE"),
        ]);
        assert_eq!(
            counts,
            PullRequestCheckCounts {
                total: 6,
                passed: 2,
                failed: 1,
                pending: 1,
                skipped: 1,
                cancelled: 0,
            }
        );
        assert_eq!(counts.label(), "2/5 passed, 1 failed, 1 running, 1 skipped");
        assert_eq!(
            PullRequestCheckCounts::from_runs(&[run("SUCCESS")]).label(),
            "1/1 passed"
        );
        // Everything skipped: no zero-denominator "0/0 passed".
        assert_eq!(
            PullRequestCheckCounts::from_runs(&[run("SKIPPED"), run("NEUTRAL")]).label(),
            "2 skipped"
        );
    }

    #[test]
    fn parse_pull_request_state_and_checks_reads_one_gh_snapshot() {
        // Shape `gh` really emits: a running CheckRun carries an empty
        // conclusion next to its IN_PROGRESS status.
        let (state, checks, counts) = parse_pull_request_state_and_checks(
            r#"{"state":"OPEN","statusCheckRollup":[
                {"__typename":"CheckRun","name":"unit","status":"COMPLETED","conclusion":"SUCCESS"},
                {"__typename":"CheckRun","name":"desktop","status":"IN_PROGRESS","conclusion":""}
            ]}"#,
        );
        assert_eq!(state.as_deref(), Some("open"));
        assert_eq!(checks.as_deref(), Some("pending"));
        assert_eq!(
            counts.map(|c| (c.total, c.passed, c.pending)),
            Some((2, 1, 1))
        );

        let (state, checks, counts) =
            parse_pull_request_state_and_checks(r#"{"state":"MERGED","statusCheckRollup":[]}"#);
        assert_eq!(state.as_deref(), Some("merged"));
        assert_eq!(checks, None);
        assert_eq!(counts, None);

        assert_eq!(
            parse_pull_request_state_and_checks("not json"),
            (None, None, None)
        );
    }

    #[test]
    fn draft_pull_request_is_listed_as_attention_needed() {
        let mut readiness = readiness();
        readiness.is_draft = Some(true);

        let rendered = format_pull_request_readiness("berlin", &readiness);

        assert!(rendered.contains("Draft: true\n"));
        assert!(rendered.contains("\nAttention needed:\n- Draft pull request\n"));
    }
}
