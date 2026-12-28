//! A failed check in the Checks panel: why, and running it again.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::check_failure::{ActionsJob, CheckFailure};

use super::{Bench, counts, run, show_checks};
use crate::strings::pull_request::checks as copy;

const REPORT: &str = "Review decision: REVIEW_REQUIRED\n\nChecks:\n\
    - build: pass - https://github.com/example/demo/actions/runs/5/job/50\n\
    - desktop: failure - https://github.com/example/demo/actions/runs/5/job/51\n\
    - unit: cancelled - https://github.com/example/demo/actions/runs/5/job/52\n\
    - outside: failure - https://ci.example.com/builds/9\n";
const DESKTOP: ActionsJob = ActionsJob {
    run: 5,
    job: Some(51),
};
const SHUT_DOWN: &str = "The runner has received a shutdown signal.";

fn bench() -> Bench {
    let bench = Bench::new()
        .pull_request("open", "failing", counts(1, 2, 0))
        .saying(|said| {
            said.report = REPORT.to_owned();
            said.runs = vec![run("CI", 129, "completed", "failure")];
        });
    bench.daemon.respond(|request| match request {
        ArchcarRequest::GetCheckFailure { workspace, .. } => Some(ArchcarResponse::CheckFailure {
            workspace: workspace.clone(),
            failure: CheckFailure {
                job: "desktop".to_owned(),
                step: Some("Test".to_owned()),
                runner: Some("mac-1".to_owned()),
                reasons: vec![SHUT_DOWN.to_owned()],
                log: "running 2 tests\ntest one ... FAILED".to_owned(),
            },
        }),
        ArchcarRequest::RerunCheck { .. } => Some(ArchcarResponse::Ack),
        _ => None,
    });
    bench
}

fn reruns(bench: &Bench) -> usize {
    bench.asked(|request| matches!(request, ArchcarRequest::RerunCheck { job, .. } if *job == DESKTOP))
}

#[test]
fn a_failed_check_shows_why_under_its_row_and_puts_it_away_again() {
    let bench = bench();
    let mut app = bench.open_checks();
    app.click("check-1-why");
    app.settle();
    for words in [SHUT_DOWN, "Stopped at Test, on mac-1"] {
        assert!(app.has_text(words), "{words}");
    }
    assert!(app.has("check-1-log"));
    app.assert_accessible();
    app.click("check-1-why");
    assert!(!app.has("check-1-explanation"));
}

#[test]
fn only_a_check_that_stopped_on_github_actions_offers_it() {
    let app = bench().open_checks();
    assert!(!app.has("check-0-why") && !app.has("check-0-rerun"), "passed");
    assert!(app.has("check-2-why") && app.has("check-2-rerun"), "cancelled");
    assert!(app.has_text("Cancelled"));
    assert!(!app.has("check-3-why") && !app.has("check-3-rerun"), "elsewhere");
}

#[test]
fn a_check_runs_again_and_the_lists_are_read_again() {
    let bench = bench();
    let mut app = bench.open_checks();
    app.click("check-1-why");
    app.settle();
    let runs = |bench: &Bench| {
        bench.asked(|request| matches!(request, ArchcarRequest::ListWorkflowRuns { .. }))
    };
    let before = runs(&bench);
    app.click("check-1-rerun");
    app.settle();
    assert_eq!(reruns(&bench), 1);
    assert_eq!(runs(&bench), before + 1);
    assert!(!app.has("check-1-explanation"), "it was about the last try");
    assert!(app.state().overlays.toasts.messages().contains(&copy::RUNNING_AGAIN));
}

#[test]
fn what_cannot_be_read_or_run_again_says_so() {
    let bench = bench();
    bench.daemon.respond(|request| {
        matches!(
            request,
            ArchcarRequest::GetCheckFailure { .. } | ArchcarRequest::RerunCheck { .. }
        )
        .then(|| ArchcarResponse::Error {
            message: "the run is still in progress".to_owned(),
        })
    });
    let mut app = bench.open_checks();
    app.click("check-1-why");
    app.settle();
    assert!(app.has_text(copy::WHY_NOT_LOADED));
    assert!(app.has_text("the run is still in progress"));
    app.click("check-1-rerun");
    app.settle();
    assert!(app.state().overlays.toasts.messages().contains(&copy::NOT_RUN_AGAIN));
    app.click("check-1-rerun");
    app.settle();
    assert_eq!(reruns(&bench), 2, "it can be tried again");
}

#[test]
fn renders_the_reason_dark_and_light() {
    for mode in ["dark", "light"] {
        let builder = bench().builder();
        let builder = if mode == "light" { builder.light() } else { builder };
        let mut app = builder.start();
        show_checks(&mut app);
        app.click("check-1-why");
        app.settle();
        assert!(app.snapshot(&format!("pull-request-why-{mode}")).exists());
    }
}
