//! Why a pull request check failed: the job's step, what the runner said,
//! and the end of its log. Also what it takes to run it again.
//!
//! A runner that is shut down or loses its connection writes nothing to the
//! log. GitHub keeps that as an annotation on the job, so it is asked for as
//! well: "the runner received a shutdown signal" is the whole answer then.
//!
//! Everything goes through `gh` in the workspace's own checkout. A client
//! names a job by number and never a repository, so it cannot reach another
//! one through this.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How many lines of the log's end are kept.
const LOG_LINES: usize = 200;

/// A GitHub Actions job, or a whole run when `job` is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionsJob {
    pub run: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<i64>,
}

impl ActionsJob {
    /// The job a check's or a run's web address names. `None` for a check
    /// that is not a GitHub Actions one, which cannot be read or run again.
    pub fn from_url(url: &str) -> Option<Self> {
        let (_, rest) = url.split_once("/actions/runs/")?;
        let rest = rest.split(['?', '#']).next()?;
        let mut parts = rest.split('/');
        let run = parts.next()?.parse().ok()?;
        let mut job = None;
        while let Some(part) = parts.next() {
            if part == "job" {
                job = parts.next().and_then(|id| id.parse().ok());
            }
        }
        Some(Self { run, job })
    }
}

/// What is known about why a job did not pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckFailure {
    /// The job's name.
    pub job: String,
    /// The step it stopped at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The machine it ran on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    /// What GitHub and the runner said about it, in their own words.
    #[serde(default)]
    pub reasons: Vec<String>,
    /// The end of the log of what failed. Empty when there is none.
    #[serde(default)]
    pub log: String,
}

/// The arguments to `gh` that run `job` again.
pub(crate) fn rerun_args(job: ActionsJob) -> Vec<String> {
    let mut args = vec!["run".to_owned(), "rerun".to_owned()];
    match job.job {
        Some(id) => args.extend(["--job".to_owned(), id.to_string()]),
        None => args.extend([job.run.to_string(), "--failed".to_owned()]),
    }
    args
}

/// The arguments to `gh` that print a job's log: only the steps that failed,
/// or all of it.
pub(crate) fn log_args(job_id: i64, only_failed: bool) -> Vec<String> {
    let which = if only_failed { "--log-failed" } else { "--log" };
    ["run", "view", "--job", &job_id.to_string(), which]
        .map(str::to_owned)
        .to_vec()
}

/// `gh` fills in the owner and the name from the checkout.
pub(crate) fn api_args(path: &str) -> Vec<String> {
    vec!["api".to_owned(), format!("repos/{{owner}}/{{repo}}/{path}")]
}

/// The job of a run to explain: the first that failed, else the first that
/// was cancelled or ran out of time.
pub(crate) fn job_to_explain(jobs: &str) -> Option<i64> {
    let jobs: Value = serde_json::from_str(jobs).ok()?;
    let jobs = jobs.get("jobs")?.as_array()?;
    let first = |wanted: &[&str]| {
        jobs.iter()
            .find(|job| conclusion(job).is_some_and(|ended| wanted.contains(&ended)))
            .and_then(|job| job.get("id")?.as_i64())
    };
    first(&["failure", "startup_failure"]).or_else(|| first(&["timed_out", "cancelled"]))
}

fn conclusion(value: &Value) -> Option<&str> {
    value.get("conclusion")?.as_str()
}

fn text(value: &Value, field: &str) -> Option<String> {
    let text = value.get(field)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The job itself: its name, its runner, and the step it stopped at.
pub(crate) fn parse_job(output: &str) -> CheckFailure {
    let Ok(job) = serde_json::from_str::<Value>(output) else {
        return CheckFailure::default();
    };
    let steps = job.get("steps").and_then(Value::as_array);
    let step = steps.into_iter().flatten().find(|step| {
        conclusion(step).is_some_and(|ended| !matches!(ended, "success" | "skipped" | "neutral"))
    });
    CheckFailure {
        job: text(&job, "name").unwrap_or_default(),
        step: step.and_then(|step| text(step, "name")),
        runner: text(&job, "runner_name"),
        ..CheckFailure::default()
    }
}

/// What the annotations on a job say went wrong. GitHub adds "Process
/// completed with exit code 1." to nearly every failure; it is kept only
/// when it is all there is.
pub(crate) fn parse_reasons(output: &str) -> Vec<String> {
    let annotations: Vec<Value> = serde_json::from_str(output).unwrap_or_default();
    let mut reasons: Vec<String> = Vec::new();
    for annotation in &annotations {
        let failure = annotation.get("annotation_level").and_then(Value::as_str) == Some("failure");
        let Some(message) = text(annotation, "message").filter(|_| failure) else {
            continue;
        };
        if !reasons.contains(&message) {
            reasons.push(message);
        }
    }
    let telling = |reason: &String| !reason.starts_with("Process completed with exit code");
    if reasons.iter().any(telling) {
        reasons.retain(telling);
    }
    reasons
}

/// The end of a log as `gh` prints it, without the job, step and time that
/// start each line, and without colours.
pub(crate) fn tidy_log(output: &str) -> String {
    let lines: Vec<String> = output
        .lines()
        .map(|line| {
            let said = line.splitn(3, '\t').nth(2).unwrap_or(line);
            let said = said.trim_start_matches('\u{feff}');
            without_colours(without_time(said))
        })
        .collect();
    let start = lines.len().saturating_sub(LOG_LINES);
    let end = lines[start..].join("\n");
    crate::redaction::redact_sensitive_text(end.trim_end())
}

/// `2026-12-28T05:00:00.1234567Z error` without its first word, when that is
/// a time.
fn without_time(line: &str) -> &str {
    match line.split_once(' ') {
        Some((time, said)) if is_time(time) => said,
        None if is_time(line) => "",
        _ => line,
    }
}

fn is_time(word: &str) -> bool {
    word.ends_with('Z')
        && word.as_bytes().get(4) == Some(&b'-')
        && word.as_bytes().get(10) == Some(&b'T')
}

fn without_colours(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '\u{1b}' && letters.peek() == Some(&'[') {
            letters.next();
            for code in letters.by_ref() {
                if code.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(letter);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_read_from_its_address() {
        let of = ActionsJob::from_url;
        let base = "https://github.com/example/demo/actions/runs/123";
        let run = ActionsJob {
            run: 123,
            job: None,
        };
        let job = ActionsJob {
            job: Some(456),
            ..run
        };
        assert_eq!(of(base), Some(run));
        assert_eq!(of(&format!("{base}/job/456")), Some(job));
        assert_eq!(of(&format!("{base}/job/456?pr=7#step:3:1")), Some(job));
        assert_eq!(of(&format!("{base}/attempts/2")), Some(run));
        assert_eq!(of("https://ci.example.com/builds/9"), None);
        assert_eq!(of("https://github.com/e/d/actions/runs/latest"), None);
    }

    #[test]
    fn a_job_runs_again_alone_and_a_run_with_what_failed_in_it() {
        let mut job = ActionsJob {
            run: 1,
            job: Some(2),
        };
        assert_eq!(rerun_args(job), ["run", "rerun", "--job", "2"]);
        job.job = None;
        assert_eq!(rerun_args(job), ["run", "rerun", "1", "--failed"]);
    }

    #[test]
    fn the_job_to_explain_is_the_one_that_failed() {
        let jobs = r#"{"jobs":[
            {"id":1,"conclusion":"success"},
            {"id":2,"conclusion":"cancelled"},
            {"id":3,"conclusion":"failure"}
        ]}"#;
        assert_eq!(job_to_explain(jobs), Some(3));
        let jobs =
            r#"{"jobs":[{"id":1,"conclusion":"success"},{"id":2,"conclusion":"cancelled"}]}"#;
        assert_eq!(job_to_explain(jobs), Some(2));
        assert_eq!(
            job_to_explain(r#"{"jobs":[{"id":1,"conclusion":null}]}"#),
            None
        );
        assert_eq!(job_to_explain("not json"), None);
    }

    #[test]
    fn a_job_says_where_it_stopped_and_on_what() {
        let failure = parse_job(
            r#"{"name":"desktop","runner_name":"mac-1","steps":[
                {"name":"Set up","conclusion":"success"},
                {"name":"Lint","conclusion":"skipped"},
                {"name":"Test","conclusion":"failure"},
                {"name":"Upload","conclusion":"cancelled"}
            ]}"#,
        );
        assert_eq!(failure.job, "desktop");
        assert_eq!(failure.step.as_deref(), Some("Test"));
        assert_eq!(failure.runner.as_deref(), Some("mac-1"));
        let never_started = parse_job(r#"{"name":"desktop","runner_name":"","steps":[]}"#);
        assert_eq!((never_started.step, never_started.runner), (None, None));
        assert_eq!(parse_job("not json"), CheckFailure::default());
    }

    #[test]
    fn the_runners_own_reason_comes_before_an_exit_code() {
        let shutdown = "The runner has received a shutdown signal.";
        let said = format!(
            r#"[{{"annotation_level":"warning","message":"Node 16 is old"}},
                {{"annotation_level":"failure","message":"Process completed with exit code 143."}},
                {{"annotation_level":"failure","message":"{shutdown}"}},
                {{"annotation_level":"failure","message":"{shutdown}"}}]"#
        );
        assert_eq!(parse_reasons(&said), [shutdown]);
        let only_a_code =
            r#"[{"annotation_level":"failure","message":"Process completed with exit code 1."}]"#;
        assert_eq!(
            parse_reasons(only_a_code),
            ["Process completed with exit code 1."]
        );
        assert!(parse_reasons("not json").is_empty());
    }

    #[test]
    fn a_log_loses_its_prefixes_and_colours_and_keeps_its_end() {
        let log = "unit\tTest\t\u{feff}2026-12-28T05:00:00.1234567Z running 2 tests\n\
                   unit\tTest\t2026-12-28T05:00:01.1234567Z \u{1b}[31mFAILED\u{1b}[0m one\ttab\n\
                   unit\tTest\t2026-12-28T05:00:02.1234567Z\n\
                   unit\tTest\tno time here\n";
        assert_eq!(
            tidy_log(log),
            "running 2 tests\nFAILED one\ttab\n\nno time here"
        );
        let long: String = (0..500).map(|n| format!("j\ts\tline {n}\n")).collect();
        let kept = tidy_log(&long);
        assert_eq!(kept.lines().count(), LOG_LINES);
        assert!(kept.ends_with("line 499"));
    }
}
