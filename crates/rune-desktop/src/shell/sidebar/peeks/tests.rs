//! The cards that say more about a sidebar row.

use crate::daemon::{DaemonError, DaemonId};
use crate::strings::sidebar_peeks as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

#[test]
fn a_remote_saved_machine_with_an_unreadable_list_does_not_claim_to_be_local() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_identity(DaemonId::Saved("ghost".into()));
    daemon.fail_machines(Some(DaemonError::Unreachable("no such file".into())));
    let mut app = Harness::builder().daemon(daemon).start();
    app.hover("machine-switcher-trigger");
    app.advance(1.0);
    app.snapshot("sidebar-machine-peek-unknown-address-dark");
    assert!(
        !app.has_text(copy::ON_THIS_COMPUTER),
        "must not claim locality it can't back up"
    );
    assert!(
        app.has_text(copy::REMOTE_MACHINE),
        "Place still says remote"
    );
    assert!(
        app.has_text(copy::CONNECTION_UNKNOWN),
        "Connection agrees it doesn't know the address"
    );
}
