//! After a merge the strip offers a new branch in the same workspace.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::{Bench, WORKSPACE, counts};
use crate::strings::pull_request as copy;
use crate::testing::Harness;

const BUTTON: &str = "pull-request-continue";

fn merged() -> Bench {
    Bench::new().pull_request("merged", "passing", counts(12, 0, 0))
}

fn asked(bench: &Bench) -> usize {
    let requests = bench.daemon.requests();
    let wanted = ArchcarRequest::ContinueOnNewBranch {
        workspace: WORKSPACE.to_owned(),
        branch: None,
    };
    requests.into_iter().filter(|request| *request == wanted).count()
}

fn toasts(harness: &Harness) -> String {
    harness.state().overlays.toasts.messages().join("|")
}

#[test]
fn a_merged_workspace_goes_on_on_a_new_branch() {
    let bench = merged();
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ContinueOnNewBranch { .. }).then(|| {
            ArchcarResponse::WorkspaceUpdated {
                name: WORKSPACE.to_owned(),
            }
        })
    });
    let mut harness = bench.open();
    assert!(!harness.has("pull-request-action"));
    assert!(harness.has_text(copy::CONTINUE));
    harness.assert_accessible();
    harness.click(BUTTON);
    harness.settle();
    assert_eq!(asked(&bench), 1);
    assert!(toasts(&harness).contains(copy::CONTINUED));
}

#[test]
fn a_refusal_says_why_and_the_button_comes_back() {
    let bench = merged();
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ContinueOnNewBranch { .. }).then(|| {
            ArchcarResponse::Error {
                message: "an agent is still working".to_owned(),
            }
        })
    });
    let mut harness = bench.open();
    harness.click(BUTTON);
    harness.settle();
    assert!(toasts(&harness).contains(copy::NOT_CONTINUED));
    harness.click(BUTTON);
    harness.settle();
    assert_eq!(asked(&bench), 2);
}

#[test]
fn an_open_or_closed_pull_request_does_not_offer_it() {
    for state in ["open", "closed"] {
        let harness = Bench::new()
            .pull_request(state, "passing", counts(12, 0, 0))
            .open();
        assert!(!harness.has(BUTTON), "{state}");
    }
}

#[test]
fn renders_the_merged_strip_dark_and_light() {
    let mut dark = merged().open();
    assert!(dark.snapshot("pull-request-merged-dark").exists());
    let mut light = merged().builder().light().start();
    assert!(light.snapshot("pull-request-merged-light").exists());
}
