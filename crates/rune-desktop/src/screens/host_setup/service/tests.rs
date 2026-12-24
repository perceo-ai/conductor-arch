//! The background service card: each state in dark and light, and install,
//! remove and the tool check run against the fake daemon.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::service::{ServiceDoctorReport, ServiceDoctorRow, ServiceStatus};

use super::super::tests::{MODES, daemon};
use super::{Manager, ToolState};
use crate::state::Route;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::service as copy;
use crate::testing::{FakeDaemon, Harness};
use crate::ui::AsyncAction;

const LISTEN: &str = "0.0.0.0:7420";

pub fn status(installed: bool, running: bool) -> ServiceStatus {
    ServiceStatus {
        manager: "launchd".to_owned(),
        installed,
        running,
        unit_path: installed
            .then(|| "/Users/sam/Library/LaunchAgents/ai.perceo.archductor.archcar.plist".to_owned()),
        listen: installed.then(|| LISTEN.to_owned()),
        boot_persistent: false,
        path: Some("/usr/bin:/bin".to_owned()),
        warnings: Vec::new(),
        detail: "launchd: running".to_owned(),
    }
}

fn tool(name: &str, command: &str, state: ToolState, required: bool) -> ServiceDoctorRow {
    let path = format!("/opt/homebrew/bin/{command}");
    ServiceDoctorRow {
        name: name.to_owned(),
        command: command.to_owned(),
        resolved: (state == ToolState::Found).then(|| path.clone()),
        host_resolved: (state != ToolState::Missing).then_some(path),
        required,
        detail: String::new(),
    }
}

fn report(status: ServiceStatus, ok: bool) -> ServiceDoctorReport {
    let gh = if ok {
        ToolState::Found
    } else {
        ToolState::OutsideService
    };
    ServiceDoctorReport {
        status,
        path: "/usr/bin:/bin".to_owned(),
        path_source: "unit".to_owned(),
        rows: vec![
            tool("Git", "git", ToolState::Found, true),
            tool("GitHub CLI", "gh", gh, true),
            tool("Claude", "claude", ToolState::Found, false),
            tool("Codex", "codex", ToolState::Missing, false),
        ],
        ok,
        feedback: "The daemon can reach everything it needs.".to_owned(),
    }
}

/// Serve this card from a service that starts as `initial` and changes as
/// it is installed and removed.
fn serve(daemon: &FakeDaemon, initial: ServiceStatus, tools_ok: bool) {
    let current = Arc::new(Mutex::new(initial));
    daemon.respond(move |request| {
        let mut current = current.lock().unwrap_or_else(PoisonError::into_inner);
        match request {
            ArchcarRequest::GetServiceStatus => {}
            ArchcarRequest::InstallService { input } => {
                *current = ServiceStatus {
                    listen: input.listen.clone(),
                    ..status(true, true)
                };
            }
            ArchcarRequest::UninstallService => *current = status(false, false),
            ArchcarRequest::ServiceDoctor => {
                return Some(ArchcarResponse::ServiceDoctorReport {
                    report: report(current.clone(), tools_ok),
                });
            }
            _ => return None,
        }
        Some(ArchcarResponse::ServiceStatus {
            status: current.clone(),
        })
    });
}

/// A healthy machine: the service is installed and running.
pub fn respond(daemon: &FakeDaemon) {
    serve(daemon, status(true, true), true);
}

fn open(initial: ServiceStatus, dark: bool) -> Harness {
    let daemon = daemon();
    serve(&daemon, initial, false);
    let builder = Harness::builder()
        .daemon(daemon)
        .route(Route::HostSetup)
        .size(1280.0, 1400.0);
    if dark { builder } else { builder.light() }.start()
}

fn sent(harness: &Harness, wanted: fn(&ArchcarRequest) -> bool) -> usize {
    harness
        .daemon
        .requests()
        .iter()
        .filter(|request| wanted(request))
        .count()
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
        .find("service-card")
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
    let stopped = ServiceStatus {
        warnings: vec!["The service file points at a version that is no longer installed.".to_owned()],
        boot_persistent: true,
        ..status(true, false)
    };
    let unsupported = ServiceStatus {
        manager: "unsupported".to_owned(),
        ..status(false, false)
    };
    let states = [
        ("not-installed", status(false, false), shared::NOT_SET_UP),
        ("running", status(true, true), shared::RUNNING),
        ("stopped", stopped, shared::STOPPED),
        ("unsupported", unsupported, shared::UNAVAILABLE),
    ];
    for (name, initial, word) in states {
        for (dark, mode) in MODES {
            let mut harness = open(initial.clone(), dark);
            assert_eq!(pill(&harness).as_deref(), Some(word), "{name}");
            assert!(
                harness
                    .snapshot(&format!("host-setup-service-{name}-{mode}"))
                    .exists()
            );
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_tool_check_and_a_bad_address_render_dark_and_light() {
    for (dark, mode) in MODES {
        let mut harness = open(status(true, true), dark);
        harness.click("service-check-button");
        harness.type_into("service-listen", "not an address");
        assert!(harness.has_text(copy::LISTEN_INVALID));
        harness.snapshot(&format!("host-setup-service-tools-{mode}"));
        if dark {
            harness.dump_tree("host-setup-service-tools");
        }
        harness.assert_accessible();
    }
}

#[test]
fn a_failed_read_says_why_and_offers_a_retry() {
    for (dark, mode) in MODES {
        let fake = daemon();
        fake.respond(|request| {
            matches!(request, ArchcarRequest::GetServiceStatus).then(|| ArchcarResponse::Error {
                message: "The service manager did not answer.".to_owned(),
            })
        });
        let builder = Harness::builder().daemon(fake).route(Route::HostSetup);
        let mut harness = if dark { builder } else { builder.light() }.start();
        assert!(harness.has("service-card-problem"));
        assert!(harness.has("service-card-retry"));
        harness.snapshot(&format!("host-setup-service-failed-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn the_manager_is_named_in_words_never_by_its_id() {
    let harness = open(status(true, true), true);
    assert!(harness.has_text(copy::manager(Manager::Launchd)));
    let raw: Vec<String> = harness
        .texts()
        .into_iter()
        .filter(|text| text.contains("launchd"))
        .collect();
    assert!(raw.is_empty(), "the manager's id is on screen: {raw:?}");
    assert_eq!(Manager::decode("systemd"), Manager::Systemd);
    assert_eq!(Manager::decode("scheduled-task"), Manager::ScheduledTask);
    assert_eq!(Manager::decode("something-newer"), Manager::Unknown);
    assert!(!Manager::decode("unsupported").can_install());
}

#[test]
fn installing_sends_the_typed_address_and_shows_the_running_service() {
    let mut harness = open(status(false, false), true);
    assert!(!harness.has("service-remove-button"), "nothing to remove yet");
    harness.type_into("service-listen", LISTEN);
    assert!(harness.has_text(copy::LISTEN_NETWORK));
    harness.click("service-install-button");
    let listens: Vec<Option<String>> = harness
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::InstallService { input } => Some(input.listen),
            _ => None,
        })
        .collect();
    assert_eq!(listens, [Some(LISTEN.to_owned())]);
    assert!(
        harness.daemon.requests().iter().all(|request| !matches!(
            request,
            ArchcarRequest::InstallService { input } if input.no_listen
        )),
        "a typed address never also asks for no listener"
    );
    let state = &harness.state().screens.host_setup.service;
    assert_eq!(state.install, AsyncAction::Done(copy::INSTALLED.to_owned()));
    assert_eq!(pill(&harness).as_deref(), Some(shared::RUNNING));
    assert!(harness.has("service-remove-button"));
}

#[test]
fn a_blank_address_installs_with_no_listener_and_a_bad_one_sends_nothing() {
    let mut harness = open(status(false, false), true);
    harness.type_into("service-listen", "localhost");
    harness.click("service-install-button");
    assert_eq!(
        sent(&harness, |request| matches!(
            request,
            ArchcarRequest::InstallService { .. }
        )),
        0,
        "text that is not an address is never sent"
    );
    assert!(harness.has_text(copy::LISTEN_INVALID));
    assert!(!harness.has("service-listen-hint"));

    let mut harness = open(status(false, false), true);
    harness.click("service-install-button");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::InstallService { input } if input.listen.is_none() && input.no_listen
    )));
}

#[test]
fn removing_asks_first_and_cancelling_sends_nothing() {
    let removals = |harness: &Harness| {
        sent(harness, |request| {
            matches!(request, ArchcarRequest::UninstallService)
        })
    };
    let mut harness = open(status(true, true), true);
    harness.click("service-remove-button");
    assert!(harness.has_text(copy::REMOVE_ASK));
    assert_eq!(removals(&harness), 0, "nothing is sent before the answer");
    assert_eq!(
        harness.focused().as_deref(),
        Some("prompt-cancel"),
        "Return alone removes nothing"
    );
    harness.click("prompt-cancel");
    assert_eq!(removals(&harness), 0);
    assert_eq!(pill(&harness).as_deref(), Some(shared::RUNNING));

    harness.click("service-remove-button");
    harness.click("prompt-confirm");
    assert_eq!(removals(&harness), 1);
    let state = &harness.state().screens.host_setup.service;
    assert_eq!(state.remove, AsyncAction::Done(copy::REMOVED.to_owned()));
    assert_eq!(pill(&harness).as_deref(), Some(shared::NOT_SET_UP));
    assert!(harness.has_text(copy::REMOVED), "the answer stays on the card");
}

#[test]
fn the_tool_check_lists_each_tool_and_what_to_do_about_it() {
    let mut harness = open(status(true, true), true);
    assert!(!harness.has("service-tools"));
    harness.click("service-check-button");
    let tree = harness.tree();
    let list = tree.find("service-tools").expect("the tool list");
    assert_eq!(list.name.as_deref(), Some(copy::TOOLS));
    let outside = tree.find("service-tool-1").expect("the second tool");
    assert_eq!(
        outside.name.as_deref(),
        Some(copy::tool_row("GitHub CLI", ToolState::OutsideService).as_str())
    );
    assert!(harness.has_text(copy::tool_state(ToolState::Missing)));
    assert!(harness.has_text(copy::TOOLS_NOT_OK));
    assert!(
        !harness.has_text("The daemon can reach everything it needs."),
        "the daemon's own wording stays off the card"
    );

    // Installing again replaces the service the check described.
    harness.click("service-install-button");
    assert!(!harness.has("service-tools"));
}

#[test]
fn a_refused_install_says_why_and_can_be_tried_again() {
    let fake = daemon();
    serve(&fake, status(false, false), true);
    fake.respond(|request| {
        matches!(request, ArchcarRequest::InstallService { .. }).then(|| ArchcarResponse::Error {
            message: "Sign in to this machine once so the service can start.".to_owned(),
        })
    });
    let mut harness = Harness::builder()
        .daemon(fake)
        .route(Route::HostSetup)
        .start();
    harness.click("service-install-button");
    let tree = harness.tree();
    let button = tree.find("service-install-button").expect("the button");
    assert!(!button.has_state("disabled"), "a failure can be retried");
    assert!(harness.has_text("Sign in to this machine once so the service can start."));
}
