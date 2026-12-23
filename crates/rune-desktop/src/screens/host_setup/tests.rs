//! The page as a whole: every section renders in dark and light with a clean
//! element tree. Each card's states and flows are tested beside the card,
//! in `<card>/tests.rs`; the helpers here are what those share.

use super::{Section, daemon_update, mcp, pairing, readiness, service, show, skills, usage};
use crate::state::Route;
use crate::testing::{FakeDaemon, Harness, fixtures};

/// A daemon that answers every request this screen makes with a healthy
/// machine. A test adds its own `respond` on top to script one card.
#[must_use]
pub fn daemon() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    respond(&daemon);
    daemon
}

/// Teach `daemon` those answers. The settings screen's tests use this to
/// put a healthy machine behind the cards it draws.
pub fn respond(daemon: &FakeDaemon) {
    service::tests::respond(daemon);
    daemon_update::tests::respond(daemon);
    pairing::tests::respond(daemon);
    readiness::tests::respond(daemon);
    mcp::tests::respond(daemon);
    skills::tests::respond(daemon);
    usage::tests::respond(daemon);
}

/// A machine's answer about its version, for tests outside this screen.
pub use super::daemon_update::tests::status as update_status;

/// The app on this screen, showing `section`, against `daemon`.
#[must_use]
pub fn open(daemon: FakeDaemon, dark: bool, section: Section) -> Harness {
    // Tall enough that every card of a section is on screen at once.
    let builder = Harness::builder()
        .daemon(daemon)
        .route(Route::HostSetup)
        .size(PAGE.0, PAGE.1);
    let builder = if dark { builder } else { builder.light() };
    let mut harness = builder.start();
    harness.change(|app| show(app, section));
    harness
}

/// The window the tests draw this screen in.
const PAGE: (f32, f32) = (1100.0, 1500.0);

/// `(dark, suffix)` for naming a snapshot per mode.
pub const MODES: [(bool, &str); 2] = [(true, "dark"), (false, "light")];

const fn section_name(section: Section) -> &'static str {
    match section {
        Section::Machine => "machine",
        Section::Agents => "agents",
        Section::Usage => "usage",
    }
}

#[test]
fn every_section_renders_dark_and_light_and_is_accessible() {
    for section in Section::ALL {
        for (dark, mode) in MODES {
            let mut harness = open(daemon(), dark, section);
            let name = format!("host-setup-{}-{mode}", section_name(section));
            assert!(harness.snapshot(&name).exists());
            if dark {
                harness.dump_tree(&format!("host-setup-{}", section_name(section)));
            }
            harness.assert_accessible();
        }
    }
}

#[test]
fn tabs_switch_sections_and_say_which_is_current() {
    let mut harness = open(daemon(), true, Section::Machine);
    let tree = harness.tree();
    let first = tree.find("setup-tabs-0").expect("the first tab");
    assert_eq!(first.role, "tab");
    assert!(first.has_state("selected"), "{first:?}");
    harness.click("setup-tabs-2");
    assert_eq!(harness.state().screens.host_setup.section, Section::Usage);
    assert!(harness.has("usage-card"));
}

#[test]
fn a_machine_switch_forgets_what_the_old_machine_said() {
    let mut harness = open(daemon(), true, Section::Machine);
    assert!(harness.state().screens.host_setup.service.status.value().is_some());
    harness.dispatch(crate::update::Msg::MachineChanged {
        daemon: crate::daemon::DaemonId::Saved("studio.local:7420".to_owned()),
        label: "studio".to_owned(),
    });
    assert_eq!(harness.state().screens.host_setup.section, Section::Machine);
    assert_ne!(harness.state().nav.current(), &Route::HostSetup);
}
