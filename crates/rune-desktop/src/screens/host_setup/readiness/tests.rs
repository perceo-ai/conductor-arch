//! The readiness card, the setup gate in its three forms, and the
//! file-access card's restart-and-recheck loop.

use std::path::PathBuf;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::doctor::{SetupReport, SetupRow, SetupRowState};
use archductor_core::file_access::{FileAccessProbe, FileAccessState};
use rune::{Key, Mods};

use super::super::Section;
use super::super::tests::{MODES, daemon, open};
use super::gate::KEY as GATE;
use super::{GateKind, Report, RowAction, RowState};
use crate::daemon::DaemonId;
use crate::os::host::{HostCall, Invocation};
use crate::os::window;
use crate::strings::host_setup as words;
use crate::strings::host_setup::readiness as copy;
use crate::testing::{FakeDaemon, Harness, Node};

const REMOTE: &str = "studio.local:7420";

fn row(name: &str, state: SetupRowState, detail: &str) -> SetupRow {
    SetupRow {
        name: name.to_owned(),
        detail: detail.to_owned(),
        state,
        required: true,
        provider_key: None,
        launchable: true,
        action: None,
    }
}

pub fn ready() -> SetupReport {
    SetupReport {
        rows: vec![
            row("GitHub CLI", SetupRowState::Ready, "Signed in as ada."),
            SetupRow {
                provider_key: Some("claude".to_owned()),
                ..row("Coding agent", SetupRowState::Ready, "Claude is signed in.")
            },
        ],
        file_access: Vec::new(),
        feedback: "Everything is ready.".to_owned(),
        complete: true,
        refresh_error: None,
    }
}

fn missing() -> SetupReport {
    SetupReport {
        rows: vec![
            row("GitHub CLI", SetupRowState::Missing, "gh was not found."),
            row("Coding agent", SetupRowState::Action, "Codex is installed but signed out."),
        ],
        feedback: "Install the GitHub tool and sign in to an agent.".to_owned(),
        complete: false,
        ..ready()
    }
}

/// Folders denied. `registered` makes it a blocker, as when a repository
/// already added lives there.
fn denied(registered: bool) -> SetupReport {
    let mut report = ready();
    report.rows.push(SetupRow {
        required: registered,
        action: Some("grant_file_access".to_owned()),
        ..row("File access", SetupRowState::Action, "Documents is blocked.")
    });
    report.file_access = vec![
        FileAccessProbe {
            root: PathBuf::from("/Users/ada/Documents"),
            state: FileAccessState::Denied,
            detail: String::new(),
            registered,
        },
        FileAccessProbe {
            root: PathBuf::from("/Users/ada/Desktop"),
            state: FileAccessState::Granted,
            detail: String::new(),
            registered: false,
        },
    ];
    report.complete = !registered;
    report
}

/// Make `daemon` answer the readiness request with `report` from now on.
pub fn answer(daemon: &FakeDaemon, report: SetupReport) {
    daemon.respond(move |request| {
        matches!(request, ArchcarRequest::GetSetupReadiness { .. }).then(|| {
            ArchcarResponse::SetupReadiness {
                report: report.clone(),
            }
        })
    });
}

/// A ready machine: what the other cards' tests run against.
pub fn respond(daemon: &FakeDaemon) {
    answer(daemon, ready());
}

fn with(report: SetupReport) -> FakeDaemon {
    let daemon = daemon();
    answer(&daemon, report);
    daemon
}

fn remote(report: SetupReport, identity: DaemonId) -> FakeDaemon {
    let daemon = with(report);
    daemon.set_identity(identity);
    daemon
}

fn gate(harness: &Harness) -> Option<GateKind> {
    let state = harness.state();
    state.screens.host_setup.readiness.gate(state.daemon.is_remote())
}

fn rechecks(harness: &Harness) -> usize {
    harness
        .daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::GetSetupReadiness { recheck: true }))
        .count()
}

fn dialog(tree: &Node) -> &Node {
    tree.walk()
        .find(|node| node.role == "dialog")
        .expect("the gate is a dialog")
}

#[test]
fn reports_are_typed_where_they_arrive() {
    let report = Report::decode(denied(true));
    assert_eq!(report.rows[0].state, RowState::Ready);
    assert_eq!(report.rows[2].action, Some(RowAction::GrantFileAccess));
    assert_eq!(report.denied.len(), 1, "only denied folders are kept");
    assert!(report.file_access_only());
    assert!(!Report::decode(missing()).file_access_only());
    let mut odd = missing();
    odd.rows[0].action = Some("something_new".to_owned());
    assert_eq!(Report::decode(odd).rows[0].action, Some(RowAction::Unknown));
}

#[test]
fn the_card_renders_each_state_dark_and_light() {
    for (dark, mode) in MODES {
        let mut harness = open(daemon(), dark, Section::Agents);
        assert!(harness.has("readiness-card"));
        assert!(harness.has_text(copy::ALL_READY));
        harness.snapshot(&format!("host-setup-readiness-ready-{mode}"));
        harness.assert_accessible();

        // Folders denied, gate put off: the card carries the request.
        let mut harness = open(with(denied(false)), dark, Section::Agents);
        harness.click(&format!("{GATE}-not-now"));
        assert!(harness.has("readiness-card-access"));
        harness.snapshot(&format!("host-setup-readiness-file-access-{mode}"));
        harness.assert_accessible();

        // No answer: the reason, and a way to ask again.
        let silent = FakeDaemon::with_inventory(crate::testing::fixtures::inventory());
        let mut harness = open(silent, dark, Section::Agents);
        assert!(harness.has("readiness-card-retry"));
        harness.snapshot(&format!("host-setup-readiness-failed-{mode}"));
    }
}

#[test]
fn the_gate_renders_its_three_forms_dark_and_light() {
    type Scripted = fn() -> FakeDaemon;
    let forms: [(&str, Scripted, GateKind); 4] = [
        ("local", || with(missing()), GateKind::Local),
        ("file-access", || with(denied(true)), GateKind::FileAccess),
        (
            "remote",
            || remote(missing(), DaemonId::Saved(REMOTE.to_owned())),
            GateKind::Remote,
        ),
        (
            "remote-pinned",
            || remote(missing(), DaemonId::EnvPinned(REMOTE.to_owned())),
            GateKind::Remote,
        ),
    ];
    for (name, daemon, kind) in forms {
        for (dark, mode) in MODES {
            let mut harness = open(daemon(), dark, Section::Machine);
            assert_eq!(gate(&harness), Some(kind), "{name}");
            harness.snapshot(&format!("host-setup-gate-{name}-{mode}"));
            if dark {
                harness.dump_tree(&format!("host-setup-gate-{name}"));
            }
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_gate_is_a_modal_that_keeps_focus_and_cannot_be_dismissed() {
    let mut harness = open(with(missing()), true, Section::Machine);
    let tree = harness.tree();
    let gate_node = dialog(&tree);
    assert_eq!(gate_node.name.as_deref(), Some(copy::GATE_TITLE));
    assert_eq!(
        harness.focused().as_deref(),
        Some(format!("{GATE}-check").as_str()),
        "focus starts on the way out"
    );
    for _ in 0..8 {
        harness.press(Key::Tab, Mods::default());
        let tree = harness.tree();
        let focused = harness.focused();
        assert!(
            focused.as_deref().is_some_and(|key| dialog(&tree).find(key).is_some()),
            "Tab left the gate for {focused:?}"
        );
    }
    harness.press(Key::Escape, Mods::default());
    assert_eq!(gate(&harness), Some(GateKind::Local), "Escape does not close it");
    assert!(dialog(&harness.tree()).find(&format!("{GATE}-check")).is_some());
    assert!(!harness.has(&format!("{GATE}-close")), "no close button");
    assert!(!harness.has(&format!("{GATE}-not-now")), "missing tools cannot be put off");
    // Each row says where it stands in words, not colour alone.
    let tree = harness.tree();
    let first = tree.find(&format!("{GATE}-row-0")).expect("the first row");
    assert_eq!(
        first.name.as_deref(),
        Some(copy::row_label("GitHub CLI", words::NOT_SET_UP).as_str())
    );
}

#[test]
fn a_probe_that_fails_does_not_gate_the_app() {
    let harness = Harness::new();
    let readiness = &harness.state().screens.host_setup.readiness;
    assert!(readiness.report.error().is_some(), "the fake has no answer");
    assert_eq!(gate(&harness), None);
    assert!(!harness.has(&format!("{GATE}-check")));
}

#[test]
fn checking_again_clears_the_gate_once_the_machine_is_ready() {
    let mut harness = open(with(missing()), true, Section::Machine);
    assert_eq!(gate(&harness), Some(GateKind::Local));
    harness.click(&format!("{GATE}-check"));
    assert_eq!(rechecks(&harness), 1);
    assert_eq!(gate(&harness), Some(GateKind::Local), "still missing");
    answer(&harness.daemon, ready());
    harness.click(&format!("{GATE}-check"));
    assert_eq!(rechecks(&harness), 2);
    assert_eq!(gate(&harness), None);
    assert!(!harness.has(&format!("{GATE}-check")));
}

#[test]
fn a_failed_refresh_says_to_restart_the_app() {
    let mut report = missing();
    report.refresh_error = Some("The shell could not be read.".to_owned());
    let harness = open(with(report), true, Section::Machine);
    assert!(harness.has_text(&copy::refresh_problem("The shell could not be read.")));
}

#[test]
fn install_links_open_in_the_browser() {
    let mut harness = open(with(missing()), true, Section::Machine);
    harness.click(&format!("{GATE}-row-0-get-0"));
    assert_eq!(harness.runtime().take_url_requests(), ["https://cli.github.com/"]);
    let tree = harness.tree();
    let agents: Vec<&str> = ["get-0", "get-1"]
        .iter()
        .filter_map(|suffix| tree.find(&format!("{GATE}-row-1-{suffix}")))
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(agents, ["Get Claude", "Get Codex"]);
}

#[test]
fn the_file_access_gate_can_be_put_off_for_this_run() {
    let mut harness = open(with(denied(true)), true, Section::Agents);
    assert_eq!(gate(&harness), Some(GateKind::FileAccess));
    assert!(harness.has(&format!("{GATE}-access")));
    assert!(!harness.has(&format!("{GATE}-row-0")), "only the folders are asked about");
    harness.click(&format!("{GATE}-not-now"));
    assert_eq!(gate(&harness), None);
    // The card on the page keeps saying what is outstanding.
    assert!(harness.has("readiness-card-access"));
    assert!(harness.has_text("/Users/ada/Documents"));
    assert!(!harness.has_text("/Users/ada/Desktop"), "granted folders are not listed");
}

#[test]
fn the_remote_gate_offers_this_computer_and_no_local_actions() {
    let saved = DaemonId::Saved(REMOTE.to_owned());
    let mut harness = open(remote(denied(true), saved), true, Section::Machine);
    assert_eq!(gate(&harness), Some(GateKind::Remote));
    assert!(harness.has_text(&copy::gate_remote(REMOTE)));
    assert!(harness.has_text(&copy::file_access_remote(REMOTE)));
    assert!(!harness.has(&format!("{GATE}-access-allow")), "the permission is granted there");
    assert!(!harness.has(&format!("{GATE}-access-reveal")));
    harness.advance(5.0);
    assert_eq!(rechecks(&harness), 0, "nothing to wait for on this computer");
    assert_eq!(harness.state().os.host.calls(), []);

    harness.click(&format!("{GATE}-use-this-computer"));
    assert!(!harness.state().daemon.is_remote());
    // The fake is every machine at once, so this computer is not ready
    // either; what matters is that the gate is now the local one.
    assert_eq!(gate(&harness), Some(GateKind::FileAccess));
}

#[test]
fn a_pinned_machine_explains_why_it_cannot_switch() {
    let pinned = DaemonId::EnvPinned(REMOTE.to_owned());
    let harness = open(remote(missing(), pinned), true, Section::Machine);
    assert!(!harness.has(&format!("{GATE}-use-this-computer")));
    assert!(harness.has_text(copy::PINNED));
    assert!(harness.has(&format!("{GATE}-check")));
}

#[test]
fn coming_back_from_settings_restarts_the_service_and_checks_again() {
    let mut harness = open(with(denied(true)), true, Section::Machine);
    let host = harness.state().os.host.clone();
    host.install("open");
    host.answer("id", "-u", Ok("501\n"));
    host.answer("launchctl", "kickstart", Ok(""));

    // While the card is up it asks again on its own.
    harness.advance(2.1);
    let polled = rechecks(&harness);
    assert!(polled >= 1, "the card rechecks while it waits");
    assert!(
        !host.calls().iter().any(|call| matches!(call, HostCall::Run(_))),
        "nothing restarts before the pane was opened"
    );

    harness.click(&format!("{GATE}-access-allow"));
    assert!(host.calls().contains(&HostCall::Launch(Invocation::new(
        "open",
        &["x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"],
    ))));
    assert!(harness.state().screens.host_setup.readiness.file_access.is_awaiting_grant());
    assert!(harness.has_text(copy::WAITING));

    // The person grants access in System Settings and comes back.
    harness.change(|app| window::focus_changed(app, false));
    answer(&harness.daemon, ready());
    harness.change(|app| window::focus_changed(app, true));
    assert!(host.calls().contains(&HostCall::Run(Invocation::new(
        "launchctl",
        &["kickstart", "-k", "gui/501/ai.perceo.archductor.archcar"],
    ))));
    assert!(rechecks(&harness) > polled);
    assert_eq!(gate(&harness), None, "the gate clears itself");
    let after = rechecks(&harness);
    harness.advance(5.0);
    assert_eq!(rechecks(&harness), after, "and the waiting stops");
}

#[test]
fn a_restart_that_fails_says_so_and_can_be_retried() {
    let mut harness = open(with(denied(true)), true, Section::Machine);
    let host = harness.state().os.host.clone();
    host.install("open");
    harness.click(&format!("{GATE}-access-allow"));
    harness.change(|app| window::focus_changed(app, false));
    harness.change(|app| window::focus_changed(app, true));
    let file_access = &harness.state().screens.host_setup.readiness.file_access;
    assert!(file_access.problem.is_some(), "launchctl is not scripted, so it fails");
    assert!(file_access.is_awaiting_grant(), "armed again for the next return");
    assert!(!file_access.is_restarting());
    assert!(harness.has(&format!("{GATE}-access-problem")));
    harness.assert_accessible();
}

#[test]
fn opening_settings_that_fails_says_so() {
    let mut harness = open(with(denied(false)), true, Section::Machine);
    harness.click(&format!("{GATE}-access-allow"));
    let file_access = &harness.state().screens.host_setup.readiness.file_access;
    assert!(file_access.problem.is_some());
    assert!(!file_access.is_awaiting_grant());
}
