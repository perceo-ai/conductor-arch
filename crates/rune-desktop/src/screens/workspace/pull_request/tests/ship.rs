//! The next step as the service sees it, and "Ship it".

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::ship::run::{ShipRun, ShipState, StartedBy};
use archductor_core::ship::{NeedsPerson, NextStep};

use super::{Bench, WORKSPACE, counts};
use crate::domain::pull_request::ship_run;
use crate::strings::pull_request as copy;
use crate::testing::Harness;

const NEXT: &str = "pull-request-action";
const SHIP: &str = "pull-request-ship";

/// A green pull request whose next step, says the service, is `step`.
fn bench(step: NextStep, run: Option<ShipRun>) -> Bench {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    bench.daemon.respond(move |request| {
        Some(match request {
            ArchcarRequest::GetNextShipStep { workspace } => ArchcarResponse::NextShipStep {
                workspace: workspace.clone(),
                text: step.describe(),
                step: step.clone(),
            },
            ArchcarRequest::TakeShipStep { workspace, .. } => ArchcarResponse::NextShipStep {
                workspace: workspace.clone(),
                text: NextStep::WaitForMerge.describe(),
                step: NextStep::WaitForMerge,
            },
            ArchcarRequest::GetShipRun { workspace } => ArchcarResponse::ShipRun {
                workspace: workspace.clone(),
                run: run.clone(),
            },
            ArchcarRequest::StartShipping {
                workspace,
                without_review_bot,
                ..
            } => ArchcarResponse::ShipRun {
                workspace: workspace.clone(),
                run: Some(ShipRun {
                    without_bot: without_review_bot.then_some(57),
                    ..ship_run(ShipState::Working, None, "Looking at the branch")
                }),
            },
            ArchcarRequest::StopShipping { workspace } => ArchcarResponse::ShipRun {
                workspace: workspace.clone(),
                run: Some(ship_run(ShipState::Stopped, None, "Stopped")),
            },
            _ => return None,
        })
    });
    bench
}

fn late() -> NextStep {
    NextStep::NeedsPerson {
        reason: NeedsPerson::ReviewBotLate,
    }
}

fn merge() -> NextStep {
    NextStep::Merge {
        head: "0123456789abcdef".to_owned(),
        base: "main".to_owned(),
    }
}

fn label(harness: &Harness, key: &str) -> Option<String> {
    harness.tree().find(key).and_then(|part| part.name.clone())
}

#[test]
fn ship_it_starts_shows_where_it_is_and_stops() {
    let bench = bench(NextStep::AnswerReview { threads: 2 }, None);
    let mut harness = bench.open();
    assert_eq!(label(&harness, NEXT).as_deref(), Some("Fix comments"));
    harness.click(SHIP);
    harness.settle();
    let started = ArchcarRequest::StartShipping {
        workspace: WORKSPACE.to_owned(),
        thread_id: None,
        without_review_bot: false,
        started_by: StartedBy::PersonInApp,
    };
    assert_eq!(bench.asked(|request| *request == started), 1);
    assert_eq!(label(&harness, NEXT).as_deref(), Some(copy::ship::STOP));
    assert!(!harness.has(SHIP));

    harness.emit(ArchcarEvent::ShipRunChanged {
        run: ship_run(ShipState::Working, None, "The agent is working"),
    });
    harness.settle();
    assert!(harness.has_text("The agent is working"));
    assert!(harness.has_text(copy::ship::BY_YOU));
    let standing = label(&harness, "pull-request-standing").unwrap();
    assert!(standing.contains("Started by you, in the app"), "{standing}");
    harness.click(NEXT);
    harness.settle();
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::StopShipping { .. })),
        1
    );
    assert!(harness.has(SHIP));
}

#[test]
fn a_late_review_can_be_gone_without() {
    let ended = ship_run(ShipState::NeedsPerson, Some(late()), &late().describe());
    let bench = bench(late(), Some(ended));
    let mut harness = bench.open();
    assert_eq!(label(&harness, NEXT).as_deref(), Some(copy::ship::WITHOUT_REVIEW));
    harness.assert_accessible();
    harness.click(NEXT);
    harness.settle();
    assert_eq!(
        bench.asked(|request| matches!(
            request,
            ArchcarRequest::StartShipping { without_review_bot: true, .. }
        )),
        1
    );
}

#[test]
fn merge_is_done_by_the_service_for_the_commit_that_was_seen() {
    let bench = bench(merge(), None);
    let mut harness = bench.open();
    assert_eq!(label(&harness, NEXT).as_deref(), Some("Merge"));
    harness.click(NEXT);
    harness.settle();
    let taken = ArchcarRequest::TakeShipStep {
        workspace: WORKSPACE.to_owned(),
        step: merge(),
    };
    assert_eq!(bench.asked(|request| *request == taken), 1);
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::QueueChatInput { .. })),
        0
    );
}

#[test]
fn a_step_that_is_refused_says_why_and_is_read_again() {
    let bench = bench(merge(), None);
    let mut harness = bench.open();
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::TakeShipStep { .. }).then(|| ArchcarResponse::Error {
            message: "Something has changed".to_owned(),
        })
    });
    let read = |bench: &Bench| {
        bench.asked(|request| matches!(request, ArchcarRequest::GetNextShipStep { .. }))
    };
    let before = read(&bench);
    harness.click(NEXT);
    harness.settle();
    assert!(harness.has_text(copy::ship::NOT_DONE));
    assert_eq!(read(&bench), before + 1);
    assert_eq!(label(&harness, NEXT).as_deref(), Some("Merge"));
}

#[test]
fn an_older_service_is_not_asked_to_ship() {
    let harness = Bench::new()
        .pull_request("open", "passing", counts(12, 0, 0))
        .open();
    assert!(!harness.has(SHIP));
    assert_eq!(label(&harness, NEXT).as_deref(), Some("Merge"));
}

#[test]
fn every_offer_fits_the_strip_in_both_themes() {
    let working = ship_run(
        ShipState::Working,
        None,
        "Wait for the checks: Rust (macos-15), Desktop and 3 more",
    );
    let cases = [
        ("ship-comments", bench(NextStep::AnswerReview { threads: 2 }, None)),
        (
            "ship-waiting",
            bench(NextStep::WaitForChecks { checks: Vec::new() }, None),
        ),
        ("ship-draft", bench(NextStep::MarkReady, None)),
        ("ship-working", bench(merge(), Some(working))),
        ("ship-late-review", bench(late(), None)),
    ];
    for (name, bench) in cases {
        let mut dark = bench.open();
        let tree = dark.tree();
        let strip = tree.find("pull-request-strip").expect("the strip").bounds;
        for key in [NEXT, SHIP] {
            if let Some(part) = tree.find(key) {
                let at = part.bounds;
                assert!(at[0] + at[2] <= strip[0] + strip[2] + 0.5, "{name}: {key} {at:?}");
                assert!(at[2] >= 24.0 && at[3] >= 24.0 - 0.5, "{name}: {key} {at:?}");
            }
        }
        dark.click("dock-toggle");
        assert!(dark.snapshot(&format!("{name}-dark")).exists());
        dark.assert_accessible();
        let mut light = bench.builder().light().start();
        light.click("dock-toggle");
        assert!(light.snapshot(&format!("{name}-light")).exists());
        light.assert_accessible();
    }
}
