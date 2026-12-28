//! The Advanced section: the recovery check and freeing disk space, what
//! they report, and what happens when they cannot run.

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::disk_care::DiskCareActivity;

use super::fake::{Files, daemon, disk_care, disk_plan};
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

#[test]
fn freeing_space_is_followed_until_it_is_done() {
    let daemon = daemon(&Files::default());
    let now = Arc::new(Mutex::new((DiskCareActivity::Idle, None)));
    let answers = Arc::clone(&now);
    daemon.respond(move |request| {
        if matches!(request, ArchcarRequest::FreeUpDisk) {
            answers.lock().unwrap().0 = DiskCareActivity::Cleaning;
        }
        matches!(request, ArchcarRequest::GetDiskCare | ArchcarRequest::FreeUpDisk).then(|| {
            let (activity, freed) = *answers.lock().unwrap();
            disk_care(activity, freed)
        })
    });
    let mut harness = advanced(daemon.clone());
    assert!(says(&harness, "Conversations take 3.9 GB and logs 6.0 GB"));
    harness.snapshot("settings-advanced-disk-dark");
    harness.assert_accessible();

    harness.click("disk-button");
    // Said first, and nothing asked for yet.
    assert!(says(&harness, &copy::disk_plan(&disk_plan())));
    harness.snapshot("settings-advanced-disk-ask-dark");
    let freeing = |daemon: &FakeDaemon| {
        let requests = daemon.requests();
        requests.iter().any(|request| matches!(request, ArchcarRequest::FreeUpDisk))
    };
    assert!(!freeing(&daemon));
    harness.click("prompt-confirm");
    assert!(freeing(&daemon));
    assert!(says(&harness, copy::DISK_CLEANING), "{:?}", harness.texts());

    now.lock().unwrap().0 = DiskCareActivity::WaitingForAgents;
    harness.advance(2.5);
    assert!(says(&harness, copy::DISK_WAITING), "{:?}", harness.texts());

    *now.lock().unwrap() = (DiskCareActivity::Idle, Some(5_368_709_120));
    harness.advance(2.5);
    assert!(says(&harness, "Freed 5.0 GB."), "{:?}", harness.texts());

    // Done: nothing is asked any more.
    let asked = daemon.requests().len();
    harness.advance(10.0);
    assert_eq!(daemon.requests().len(), asked);
}

#[test]
fn a_refused_clean_up_says_so_and_can_be_tried_again() {
    let daemon = daemon(&Files::default());
    daemon.respond(|request| {
        matches!(request, ArchcarRequest::FreeUpDisk).then(|| ArchcarResponse::Error {
            message: "busy".to_owned(),
        })
    });
    let mut harness = advanced(daemon.clone());
    harness.click("disk-button");
    harness.click("prompt-confirm");
    assert!(says(&harness, copy::DISK_FAILED), "{:?}", harness.texts());
    harness.click("disk-button");
    harness.click("prompt-confirm");
    let tries = daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::FreeUpDisk))
        .count();
    assert_eq!(tries, 2);
}

#[test]
fn a_machine_that_cannot_say_offers_to_ask_again() {
    let daemon = daemon(&Files::default());
    daemon.respond(|request| {
        matches!(request, ArchcarRequest::GetDiskCare).then(|| ArchcarResponse::Error {
            message: "unknown variant `get_disk_care`, expected one of".to_owned(),
        })
    });
    let harness = advanced(daemon);
    assert!(says(&harness, copy::DISK_UNREAD));
    assert!(!says(&harness, "unknown variant"));
}

#[test]
fn backing_out_of_freeing_up_space_deletes_nothing() {
    let daemon = daemon(&Files::default());
    let mut harness = advanced(daemon.clone());
    harness.click("disk-button");
    harness.click("prompt-cancel");
    let freed = daemon
        .requests()
        .iter()
        .any(|request| matches!(request, ArchcarRequest::FreeUpDisk));
    assert!(!freed);
}
