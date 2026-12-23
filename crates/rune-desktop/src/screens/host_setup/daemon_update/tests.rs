//! The update card: each state in dark and light, the warning when agents
//! are working, and the wait for the daemon to come back after an update.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::self_update::{AppliedUpdate, InstallChannel, UpdateStatus};

use super::super::tests::{MODES, daemon};
use crate::state::Route;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::daemon_update as copy;
use crate::testing::{FakeDaemon, Harness};
use crate::ui::AsyncAction;

const OLD: &str = "1.4.0";
const NEW: &str = "1.5.0";
/// The daemon's own refusal, from `core/src/archcar/server.rs`.
const BUSY: &str = "agents are mid-turn in payments-retry; updating restarts the daemon and would \
                    stop them. Retry when they finish, or force it";

#[must_use]
pub fn status(current: &str, latest: &str) -> UpdateStatus {
    UpdateStatus {
        current_version: current.to_owned(),
        latest_version: Some(latest.to_owned()),
        checked_at: Some(1_700_000_000),
        update_available: current != latest,
        channel: InstallChannel::Tarball,
        binary_path: "/usr/local/bin/archcar".to_owned(),
        on_disk_version: None,
        restart_pending: false,
        can_self_update: true,
        guidance: None,
        auto_update: true,
    }
}

/// What a scripted machine does when asked to update.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnApply {
    /// Installs the update and comes back running it.
    Restarts,
    /// Installs the update and never comes back.
    Hangs,
    /// Refuses unless forced: agents are working.
    AgentsWorking,
}

fn serve(daemon: &FakeDaemon, initial: UpdateStatus, on_apply: OnApply) {
    let current = Arc::new(Mutex::new(initial));
    daemon.respond(move |request| {
        let mut current = current.lock().unwrap_or_else(PoisonError::into_inner);
        match request {
            ArchcarRequest::GetUpdateStatus => {}
            ArchcarRequest::SetAutoUpdate { enabled } => current.auto_update = *enabled,
            ArchcarRequest::ApplyUpdate { force, .. } => {
                if on_apply == OnApply::AgentsWorking && !force {
                    return Some(ArchcarResponse::Error {
                        message: BUSY.to_owned(),
                    });
                }
                let update = AppliedUpdate {
                    from_version: current.current_version.clone(),
                    to_version: NEW.to_owned(),
                    downloaded: true,
                };
                if on_apply != OnApply::Hangs {
                    *current = status(NEW, NEW);
                }
                return Some(ArchcarResponse::UpdateApplied { update });
            }
            _ => return None,
        }
        Some(ArchcarResponse::UpdateStatus {
            status: current.clone(),
        })
    });
}

/// A healthy machine: up to date, updating itself.
pub fn respond(daemon: &FakeDaemon) {
    serve(daemon, status(NEW, NEW), OnApply::Restarts);
}

fn open(initial: UpdateStatus, on_apply: OnApply, dark: bool) -> Harness {
    let daemon = daemon();
    serve(&daemon, initial, on_apply);
    let builder = Harness::builder()
        .daemon(daemon)
        .route(Route::HostSetup)
        .size(1280.0, 1400.0);
    if dark { builder } else { builder.light() }.start()
}

fn applies(harness: &Harness) -> Vec<bool> {
    harness
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::ApplyUpdate { force, .. } => Some(force),
            _ => None,
        })
        .collect()
}

const VOCABULARY: [&str; 9] = [
    shared::READY,
    shared::NEEDS_ATTENTION,
    shared::NOT_SET_UP,
    shared::RUNNING,
    shared::STOPPED,
    shared::ON,
    shared::OFF,
    shared::WORKING,
    shared::UNAVAILABLE,
];

fn pill(harness: &Harness) -> Option<String> {
    harness
        .tree()
        .find("update-card")
        .and_then(|card| {
            // The pill's word is the only name in the card that comes from
            // the shared status vocabulary.
            card.walk()
                .filter_map(|node| node.name.as_deref())
                .find(|name| VOCABULARY.contains(name))
                .map(str::to_owned)
        })
}

#[test]
fn every_state_renders_dark_and_light() {
    let managed = UpdateStatus {
        channel: InstallChannel::Homebrew,
        can_self_update: false,
        guidance: Some("Update Archductor with Homebrew, then restart it.".to_owned()),
        ..status(OLD, NEW)
    };
    let development = UpdateStatus {
        channel: InstallChannel::Development,
        can_self_update: false,
        latest_version: None,
        checked_at: None,
        update_available: false,
        ..status(OLD, OLD)
    };
    let pending = UpdateStatus {
        on_disk_version: Some(NEW.to_owned()),
        restart_pending: true,
        update_available: false,
        ..status(OLD, NEW)
    };
    let states = [
        ("up-to-date", status(NEW, NEW), shared::READY),
        ("available", status(OLD, NEW), shared::NEEDS_ATTENTION),
        ("managed", managed, shared::NEEDS_ATTENTION),
        ("development", development, shared::READY),
        ("restart-pending", pending, shared::NEEDS_ATTENTION),
    ];
    for (name, initial, word) in states {
        for (dark, mode) in MODES {
            let mut harness = open(initial.clone(), OnApply::Restarts, dark);
            assert_eq!(pill(&harness).as_deref(), Some(word), "{name}");
            assert!(
                harness
                    .snapshot(&format!("host-setup-update-{name}-{mode}"))
                    .exists()
            );
            if dark && name == "available" {
                harness.dump_tree("host-setup-update-available");
            }
            harness.assert_accessible();
        }
    }
}

#[test]
fn a_machine_that_does_not_update_itself_offers_no_update_button() {
    let managed = UpdateStatus {
        can_self_update: false,
        guidance: Some("Update Archductor with Homebrew, then restart it.".to_owned()),
        ..status(OLD, NEW)
    };
    let harness = open(managed, OnApply::Restarts, true);
    assert!(!harness.has("update-apply-button"));
    assert!(!harness.has("update-auto"));
    assert!(harness.has_text("Update Archductor with Homebrew, then restart it."));
    let harness = open(status(NEW, NEW), OnApply::Restarts, true);
    assert!(!harness.has("update-apply-button"), "nothing to update to");
    assert!(harness.has_text(copy::UP_TO_DATE));
}

#[test]
fn the_switch_turns_automatic_updates_off_and_on() {
    let mut harness = open(status(NEW, NEW), OnApply::Restarts, true);
    let tree = harness.tree();
    let switch = tree.find("update-auto").expect("the switch");
    assert_eq!(switch.role, "switch");
    assert_eq!(switch.name.as_deref(), Some(copy::AUTO));
    harness.click("update-auto");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::SetAutoUpdate { enabled: false }
    )));
    let state = &harness.state().screens.host_setup.daemon_update;
    assert_eq!(state.status.value().map(|status| status.auto_update), Some(false));
    assert!(!state.auto_busy);
}

#[test]
fn updating_while_agents_work_warns_and_update_anyway_asks_first() {
    for (dark, mode) in MODES {
        let mut harness = open(status(OLD, NEW), OnApply::AgentsWorking, dark);
        harness.click("update-apply-button");
        assert_eq!(applies(&harness), [false]);
        assert!(harness.state().screens.host_setup.daemon_update.agents_busy);
        assert!(harness.has_text(copy::BUSY_TITLE));
        assert!(
            !harness.texts().iter().any(|text| text.contains("mid-turn")),
            "the daemon's refusal is not shown as it came"
        );
        harness.snapshot(&format!("host-setup-update-agents-busy-{mode}"));
        harness.assert_accessible();

        harness.click("update-anyway");
        assert!(harness.has_text(copy::FORCE_ASK));
        assert_eq!(applies(&harness), [false], "nothing is forced before the answer");
        harness.snapshot(&format!("host-setup-update-force-confirm-{mode}"));
        harness.click("prompt-cancel");
        assert_eq!(applies(&harness), [false]);

        harness.click("update-anyway");
        harness.click("prompt-confirm");
        assert_eq!(applies(&harness), [false, true]);
        let state = &harness.state().screens.host_setup.daemon_update;
        assert!(!state.agents_busy);
        assert!(state.restart.is_some(), "now waiting for the restart");
    }
}

#[test]
fn an_update_is_done_when_the_machine_comes_back_on_the_new_version() {
    for (dark, mode) in MODES {
        let mut harness = open(status(OLD, NEW), OnApply::Restarts, dark);
        harness.click("update-apply-button");
        let state = &harness.state().screens.host_setup.daemon_update;
        assert!(state.apply.is_busy(), "not done until the daemon is back");
        assert_eq!(
            state.restart.as_ref().map(|restart| restart.to_version.as_str()),
            Some(NEW)
        );
        assert_eq!(pill(&harness).as_deref(), Some(shared::WORKING));
        let tree = harness.tree();
        let button = tree.find("update-apply-button").expect("the button");
        assert_eq!(button.name.as_deref(), Some(copy::RESTARTING));
        assert!(button.has_state("disabled"));
        harness.snapshot(&format!("host-setup-update-restarting-{mode}"));

        harness.advance(1.0);
        assert!(
            harness.state().screens.host_setup.daemon_update.restart.is_some(),
            "the first look waits two seconds"
        );
        harness.advance(2.0);
        let state = &harness.state().screens.host_setup.daemon_update;
        assert!(state.restart.is_none());
        assert_eq!(state.apply, AsyncAction::Done(copy::updated(NEW)));
        assert_eq!(pill(&harness).as_deref(), Some(shared::READY));
        harness.snapshot(&format!("host-setup-update-done-{mode}"));
    }
}

#[test]
fn a_machine_that_never_comes_back_is_reported_after_a_minute() {
    let mut harness = open(status(OLD, NEW), OnApply::Hangs, true);
    harness.click("update-apply-button");
    harness.advance(30.0);
    assert!(harness.state().screens.host_setup.daemon_update.restart.is_some());
    harness.advance(31.0);
    let state = &harness.state().screens.host_setup.daemon_update;
    assert!(state.restart.is_none());
    assert_eq!(state.apply, AsyncAction::Failed(copy::restart_timed_out(NEW)));
    harness.snapshot("host-setup-update-timed-out-dark");
}

#[test]
fn a_failed_update_says_why() {
    let fake = daemon();
    serve(&fake, status(OLD, NEW), OnApply::Restarts);
    fake.respond(|request| {
        matches!(request, ArchcarRequest::ApplyUpdate { .. }).then(|| ArchcarResponse::Error {
            message: "The download did not finish.".to_owned(),
        })
    });
    let mut harness = Harness::builder()
        .daemon(fake)
        .route(Route::HostSetup)
        .size(1280.0, 1400.0)
        .start();
    harness.click("update-apply-button");
    let state = &harness.state().screens.host_setup.daemon_update;
    assert_eq!(
        state.apply,
        AsyncAction::Failed("The download did not finish.".to_owned())
    );
    assert!(!state.agents_busy);
    harness.snapshot("host-setup-update-failed-dark");
}

#[test]
fn the_card_says_in_a_sentence_why_there_is_nothing_to_press() {
    let says = |harness: &Harness, text: &str| {
        harness.texts().iter().any(|have| have.contains(text))
    };

    // A newer version is on disk and waits for a restart.
    let pending = UpdateStatus {
        restart_pending: true,
        on_disk_version: Some(NEW.to_owned()),
        ..status(OLD, NEW)
    };
    let harness = open(pending, OnApply::Restarts, true);
    assert!(says(&harness, &copy::restart_pending(Some(NEW))), "{:?}", harness.texts());

    // A build from source does not update itself.
    let development = UpdateStatus {
        channel: InstallChannel::Development,
        ..status(OLD, NEW)
    };
    let harness = open(development, OnApply::Restarts, true);
    assert!(says(&harness, copy::DEVELOPMENT), "{:?}", harness.texts());

    // Installed another way: the machine's own advice, word for word.
    let advice = "Run `brew upgrade archductor` to update.";
    let managed = UpdateStatus {
        can_self_update: false,
        guidance: Some(advice.to_owned()),
        ..status(OLD, NEW)
    };
    let harness = open(managed, OnApply::Restarts, true);
    assert!(says(&harness, advice), "{:?}", harness.texts());
    assert!(!says(&harness, copy::MANAGED));
    assert!(!harness.has("update-auto"), "no switch for what it cannot do");

    // The same with no advice: say only that it is not done from here.
    let silent = UpdateStatus {
        can_self_update: false,
        guidance: None,
        ..status(OLD, NEW)
    };
    let harness = open(silent, OnApply::Restarts, true);
    assert!(says(&harness, copy::MANAGED), "{:?}", harness.texts());

    // Never checked: no version is made up.
    let unchecked = UpdateStatus {
        latest_version: None,
        checked_at: None,
        update_available: false,
        ..status(OLD, OLD)
    };
    let harness = open(unchecked, OnApply::Restarts, true);
    assert!(says(&harness, copy::NOT_CHECKED), "{:?}", harness.texts());
    assert!(harness.has("update-facts"));
}
