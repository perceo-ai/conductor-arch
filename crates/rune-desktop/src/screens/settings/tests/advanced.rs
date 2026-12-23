//! The Advanced section's recovery check: what it reports, and what
//! happens when it cannot run.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::fake::{Files, daemon};
use crate::screens::settings::Section;
use crate::state::Route;
use crate::strings::settings::advanced as copy;
use crate::testing::{FakeDaemon, Harness};

fn advanced(daemon: FakeDaemon) -> Harness {
    let mut harness = Harness::builder().route(Route::Settings).daemon(daemon).start();
    harness.click(Section::Advanced.key());
    harness
}

fn says(harness: &Harness, text: &str) -> bool {
    harness.texts().iter().any(|have| have.contains(text))
}

#[test]
fn the_recovery_check_counts_what_it_finished() {
    let daemon = daemon(&Files::default());
    daemon.respond(|request| {
        matches!(request, ArchcarRequest::RecoverWorkspaceLifecycleJobs).then_some(
            ArchcarResponse::WorkspaceLifecycleRecovery {
                recovered: 2,
                reconciled_processes: 1,
            },
        )
    });
    let mut harness = advanced(daemon.clone());
    assert!(says(&harness, copy::RECOVERY_DETAIL));
    assert!(
        !daemon
            .requests()
            .iter()
            .any(|request| matches!(request, ArchcarRequest::RecoverWorkspaceLifecycleJobs)),
        "nothing is recovered until asked"
    );
    harness.click("recovery-button");
    assert!(says(&harness, &copy::recovered(2, 1)), "{:?}", harness.texts());
    harness.assert_accessible();
}

#[test]
fn a_recovery_check_that_cannot_run_says_so_and_can_be_run_again() {
    let daemon = daemon(&Files::default());
    let broken = Arc::new(AtomicBool::new(true));
    let answers = Arc::clone(&broken);
    // An answer of the wrong kind, as a daemon of another version gives.
    daemon.respond(move |request| {
        (matches!(request, ArchcarRequest::RecoverWorkspaceLifecycleJobs)
            && answers.load(Ordering::SeqCst))
        .then_some(ArchcarResponse::AgentProviders { providers: Vec::new() })
    });
    let mut harness = advanced(daemon);
    harness.click("recovery-button");
    assert!(says(&harness, copy::RECOVERY_FAILED), "{:?}", harness.texts());
    assert!(!says(&harness, copy::NOTHING_TO_RECOVER));
    harness.snapshot("settings-advanced-recovery-failed-dark");

    broken.store(false, Ordering::SeqCst);
    harness.click("recovery-button");
    assert!(harness.has_text(copy::NOTHING_TO_RECOVER));
    assert!(!says(&harness, copy::RECOVERY_FAILED));
}
