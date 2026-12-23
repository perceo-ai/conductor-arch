//! The machine switcher.

use crate::daemon::machines::Machine;
use crate::daemon::{DaemonError, DaemonId};
use crate::screens::settings::machines::{ADD_DIALOG, FLOW_DIALOG};
use crate::state::Route;
use crate::strings::sidebar_peeks as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

fn studio() -> Machine {
    Machine {
        id: "studio".into(),
        label: "Studio".into(),
        address: "studio.example:7420".into(),
        parsed: None,
    }
}

fn with_machines() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_machines(vec![studio()]);
    daemon
}

#[test]
fn the_switcher_lists_machines_and_switches() {
    let mut app = Harness::builder().daemon(with_machines()).start();
    app.click("machine-switcher-trigger");
    let tree = app.tree();
    let local = tree.find("machine-switcher-local").unwrap();
    assert!(local.has_state("checked"), "{local:?}");
    let saved = tree.find("machine-switcher-saved-studio").unwrap();
    assert_eq!(saved.name.as_deref(), Some("Studio"));
    assert!(!saved.has_state("checked"));
    app.snapshot("sidebar-machines-dark");
    app.assert_accessible();

    app.click("machine-switcher-saved-studio");
    assert_eq!(
        app.state().daemon.identity(),
        DaemonId::Saved("studio".into())
    );
    assert_eq!(app.state().daemon.label(), "Studio");
    let button = app.tree().find("machine-switcher-button").cloned().unwrap();
    assert_eq!(
        button.name.as_deref(),
        Some(copy::machine_button("Studio").as_str())
    );
}

#[test]
fn the_switcher_leads_to_adding_and_managing_machines() {
    let mut app = Harness::builder().daemon(with_machines()).start();
    app.click("machine-switcher-trigger");
    app.click("machine-switcher-manage");
    assert_eq!(*app.state().nav.current(), Route::Settings);
    app.click("machine-switcher-trigger");
    app.click("machine-switcher-add");
    assert!(app.state().overlays.is_open(ADD_DIALOG));
}

#[test]
fn a_list_that_cannot_be_read_says_so() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.fail_machines(Some(DaemonError::Unreachable("no such file".into())));
    let mut app = Harness::builder().daemon(daemon).start();
    app.click("machine-switcher-trigger");
    assert!(app.has_text(copy::MACHINES_UNREADABLE));
    assert!(app.has("machine-switcher-local"));
}

#[test]
fn an_app_started_for_one_machine_offers_no_switch() {
    let daemon = with_machines();
    daemon.set_identity(DaemonId::EnvPinned("10.0.0.5:7420".into()));
    let app = Harness::builder().daemon(daemon).start();
    assert!(!app.has("machine-switcher-trigger"));
    let pinned = app.tree().find("machine-pinned").cloned().unwrap();
    assert_eq!(pinned.description.as_deref(), Some(copy::MACHINE_PINNED));
    app.assert_accessible();
}

#[test]
fn a_workspace_can_be_sent_to_another_machine() {
    let mut app = Harness::builder().daemon(with_machines()).start();
    app.secondary_click("workspace-daemon-logs");
    app.click("context-menu-transfer-studio");
    // Moving stops the workspace here, so it asks first.
    assert!(app.has("prompt-confirm"));
    assert!(app.state().screens.settings.machines.flow.is_none());
    app.click("prompt-confirm");
    // The move is under way with its progress on show, or it has already
    // ended and said so.
    let state = app.state();
    assert!(state.overlays.is_open(FLOW_DIALOG) || !state.overlays.toasts.is_empty());
}

#[test]
fn resting_on_the_switcher_says_how_the_machine_is_reached() {
    let mut app = Harness::new();
    app.hover("machine-switcher-trigger");
    app.advance(1.0);
    assert!(app.has_text(copy::CONNECTION));
    assert!(app.has_text(copy::ON_THIS_COMPUTER));
    assert!(app.has_text(copy::THIS_COMPUTER));
}

fn found(name: &str, address: &str, needs_token: bool, saved: bool) -> crate::daemon::Nearby {
    crate::daemon::Nearby {
        name: name.to_owned(),
        address: address.to_owned(),
        needs_token,
        saved,
    }
}

#[test]
fn machines_found_on_tailscale_are_offered_and_one_that_needs_a_token_opens_the_dialog_filled_in() {
    let daemon = with_machines();
    daemon.set_nearby(vec![
        found("devbox", "devbox.tail1234.ts.net:7420", true, false),
        found("studio", "ssh://studio.tail1234.ts.net", false, true),
    ]);
    let mut app = Harness::builder().daemon(daemon).start();
    app.click("machine-switcher-trigger");
    let tree = app.tree();
    let item = tree
        .find("machine-switcher-nearby-0")
        .expect("the found machine");
    assert_eq!(
        item.name.as_deref(),
        Some(copy::connect_nearby("devbox", true).as_str())
    );
    assert!(
        !app.has("machine-switcher-nearby-1"),
        "a machine already saved is not offered again"
    );

    app.click("machine-switcher-nearby-0");
    assert!(app.state().overlays.is_open(ADD_DIALOG));
    let form = &app.state().screens.settings.machines.form;
    assert_eq!(form.address.text, "devbox.tail1234.ts.net:7420");
    assert_eq!(form.name.text, "devbox");
    assert!(app.has("add-machine-confirm"), "it waits for the token");
}

#[test]
fn with_nothing_found_the_switcher_lists_only_what_is_saved() {
    let mut app = Harness::builder().daemon(with_machines()).start();
    app.click("machine-switcher-trigger");
    assert!(app.has("machine-switcher-saved-studio"));
    assert!(!app.has("machine-switcher-nearby-0"));
}

/// The switcher's glyph and name start where the page rows' do, so the
/// column of icons under it is one straight line.
fn assert_in_line_with_the_pages(app: &Harness, row: &str) {
    let page = app
        .rect_in("page-dashboard", "icon")
        .expect("the Dashboard row's icon");
    let glyph = app.rect_in(row, "machine-glyph").expect("the glyph");
    assert!(
        (glyph[0] - page[0]).abs() < 0.01 && (glyph[2] - page[2]).abs() < 0.01,
        "the glyph is at {glyph:?}, the Dashboard icon at {page:?}"
    );
    let page_label = app.rect_in("page-dashboard", "label").expect("its label");
    let name = app.rect_in(row, "machine-name").expect("the name");
    assert!(
        (name[0] - page_label[0]).abs() < 0.01,
        "the name starts at {}, the Dashboard label at {}",
        name[0],
        page_label[0]
    );
    let (page_row, this_row) = (app.rect("page-dashboard").unwrap(), app.rect(row).unwrap());
    assert!(
        (page_row[3] - this_row[3]).abs() < 0.01,
        "the rows are {} and {} tall",
        this_row[3],
        page_row[3]
    );
}

#[test]
fn the_switcher_lines_up_with_the_page_rows_under_it() {
    let app = Harness::builder().daemon(with_machines()).start();
    assert_in_line_with_the_pages(&app, "machine-switcher-button");
}

#[test]
fn the_pinned_machine_line_lines_up_with_the_page_rows_under_it() {
    let daemon = with_machines();
    daemon.set_identity(DaemonId::EnvPinned("10.0.0.5:7420".into()));
    let app = Harness::builder().daemon(daemon).start();
    assert_in_line_with_the_pages(&app, "machine-pinned");
}
