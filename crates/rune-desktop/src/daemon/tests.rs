//! The connection as the whole app sees it: switching machine, answers that
//! arrive too late, and recovering from a gap in the event stream.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::events::{Signal, deliver};
use super::{DaemonError, DaemonId, SshFailure};
use crate::state::{Connection, Load, Route};
use crate::strings;
use crate::testing::{FakeDaemon, FakeInventory, Harness, fixtures};
use crate::update::Msg;

fn devbox() -> DaemonId {
    DaemonId::Saved("devbox".into())
}

fn reads(daemon: &FakeDaemon) -> usize {
    daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::ListWorkspaces))
        .count()
}

#[test]
fn switching_machine_starts_over_on_the_new_one() {
    let mut app = Harness::new();
    let first = fixtures::FIRST_WORKSPACE.to_owned();
    app.dispatch(Msg::Navigate(Route::Workspace {
        name: first.clone(),
    }));
    let before = app.state().daemon.epoch();
    assert_eq!(app.state().daemon.identity(), DaemonId::Local);

    // The other machine has nothing on it.
    app.daemon.set_inventory(FakeInventory::default());
    app.dispatch(Msg::SwitchMachine(devbox()));

    let state = app.state();
    assert_eq!(state.daemon.identity(), devbox());
    assert_eq!(state.daemon.label(), "devbox");
    assert_ne!(state.daemon.epoch(), before);
    assert_eq!(
        *state.nav.current(),
        Route::default(),
        "the old workspace is not there"
    );
    assert_eq!(*state.inventory.load(), Load::Ready);
    assert_eq!(state.inventory.workspaces(), []);
    assert!(!app.has(&format!("workspace-{first}")));
}

#[test]
fn a_reply_from_the_machine_the_app_left_is_dropped() {
    let mut app = Harness::new();
    let landed = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen = std::sync::Arc::clone(&landed);
    app.change(move |state| {
        // The answer is ready before the switch and delivered after it.
        state
            .daemon
            .clone()
            .request(ArchcarRequest::ListWorkspaces, move |_, reply| {
                *seen.lock().unwrap() = Some(reply);
            });
        crate::update::update(
            state,
            Msg::MachineChanged {
                daemon: devbox(),
                label: "Devbox".into(),
            },
        );
    });
    let reply = landed
        .lock()
        .unwrap()
        .take()
        .expect("apply ran exactly once");
    assert_eq!(reply, Err(DaemonError::Superseded));
    assert_eq!(
        *app.state().inventory.load(),
        Load::Ready,
        "the new read still landed"
    );
}

#[test]
fn a_reply_on_the_same_machine_still_lands() {
    let mut app = Harness::new();
    let landed = std::sync::Arc::new(std::sync::Mutex::new(None));
    let seen = std::sync::Arc::clone(&landed);
    app.change(move |state| {
        state
            .daemon
            .clone()
            .request(ArchcarRequest::ListWorkspaces, move |_, reply| {
                *seen.lock().unwrap() = Some(reply);
            });
        // Naming the machine it is already on is not a switch.
        crate::update::update(
            state,
            Msg::MachineChanged {
                daemon: DaemonId::Local,
                label: strings::connection::THIS_COMPUTER.into(),
            },
        );
    });
    assert!(matches!(
        landed.lock().unwrap().take(),
        Some(Ok(ArchcarResponse::Workspaces { .. }))
    ));
}

#[test]
fn a_machine_that_does_not_answer_leaves_everything_as_it_was() {
    let mut app = Harness::new();
    app.daemon
        .refuse_switch(Some(DaemonError::Ssh(SshFailure::KeyRefused)));
    let before = app.state().daemon.epoch();
    app.dispatch(Msg::SwitchMachine(devbox()));

    let state = app.state();
    assert_eq!(state.daemon.identity(), DaemonId::Local);
    assert_eq!(state.daemon.epoch(), before);
    assert!(app.has(&format!("workspace-{}", fixtures::FIRST_WORKSPACE)));
    let notice = strings::connection::switch_failed(strings::connection::SSH_KEY_REFUSED);
    assert_eq!(state.shell.notice.as_deref(), Some(notice.as_str()));
    assert!(app.has("sidebar-notice"));
    app.assert_accessible();
    app.snapshot("connection-switch-failed-dark");
}

#[test]
fn a_window_pinned_by_the_environment_cannot_switch() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_identity(DaemonId::EnvPinned("rack:7420".into()));
    let mut app = Harness::builder().daemon(daemon).start();
    assert_eq!(app.state().daemon.label(), "rack:7420");
    app.dispatch(Msg::SwitchMachine(devbox()));
    assert_eq!(
        app.state().daemon.identity(),
        DaemonId::EnvPinned("rack:7420".into())
    );
    let notice = strings::connection::switch_failed(strings::connection::PINNED);
    assert_eq!(app.state().shell.notice.as_deref(), Some(notice.as_str()));
}

#[test]
fn a_gap_in_the_event_stream_is_followed_by_a_full_re_read() {
    let mut app = Harness::new();
    let before = reads(&app.daemon);
    app.change(|state| deliver(state, Signal::Down(DaemonError::TimedOut)));
    assert_eq!(
        app.state().connection,
        Connection::Lost(Some(strings::connection::TIMED_OUT.to_owned()))
    );
    assert_eq!(
        reads(&app.daemon),
        before,
        "nothing is read while it is down"
    );

    // What was announced during the gap is gone; only reading finds it.
    app.daemon
        .update_inventory(|inventory| inventory.workspaces.clear());
    app.change(|state| deliver(state, Signal::Up));
    assert_eq!(app.state().connection, Connection::Connected);
    assert_eq!(reads(&app.daemon), before + 1);
    assert_eq!(app.state().inventory.workspaces(), []);
}

#[test]
fn resync_re_reads_on_request() {
    let mut app = Harness::new();
    let before = reads(&app.daemon);
    app.dispatch(Msg::Resync);
    assert_eq!(reads(&app.daemon), before + 1);
}

#[test]
fn events_about_the_machine_the_app_left_are_ignored() {
    let mut app = Harness::new();
    let old = fixtures::FIRST_WORKSPACE.to_owned();
    let rename = || ArchcarEvent::WorkspaceRenamed {
        old_name: fixtures::FIRST_WORKSPACE.to_owned(),
        new_name: "renamed-elsewhere".to_owned(),
    };
    let late = Signal::Events {
        from: devbox(),
        events: vec![rename()],
    };
    let before = reads(&app.daemon);
    app.change(|state| deliver(state, late));
    assert!(app.state().inventory.workspace(&old).is_some());
    assert_eq!(reads(&app.daemon), before, "it did not even prompt a read");

    // The same announcement about the machine on show is acted on.
    app.daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == fixtures::FIRST_WORKSPACE {
                workspace.name = "renamed-elsewhere".to_owned();
            }
        }
    });
    let current = Signal::Events {
        from: DaemonId::Local,
        events: vec![rename()],
    };
    app.change(|state| deliver(state, current));
    assert!(
        app.state()
            .inventory
            .workspace("renamed-elsewhere")
            .is_some()
    );
}

#[test]
fn the_selection_moving_under_the_app_is_followed() {
    let mut app = Harness::new();
    app.daemon.set_inventory(FakeInventory::default());
    app.change(|state| {
        deliver(
            state,
            Signal::Moved {
                daemon: devbox(),
                label: "Devbox".into(),
            },
        );
    });
    assert_eq!(app.state().daemon.identity(), devbox());
    assert_eq!(app.state().inventory.workspaces(), []);
}

#[test]
fn a_lost_connection_names_the_machine_it_is_reaching_for() {
    for (light, name) in [(false, "dark"), (true, "light")] {
        let daemon = FakeDaemon::with_inventory(fixtures::inventory());
        daemon.set_identity(devbox());
        let builder = Harness::builder().daemon(daemon);
        let mut app = if light { builder.light() } else { builder }.start();
        app.change(|state| deliver(state, Signal::Down(DaemonError::TimedOut)));

        assert!(app.has_text(&strings::connection::reconnecting_to("devbox")));
        let tree = app.dump_tree(&format!("connection-lost-{name}"));
        assert_eq!(tree.find("sidebar-notice").unwrap().role, "status");
        app.assert_accessible();
        app.snapshot(&format!("connection-lost-{name}"));
    }
}

#[test]
fn an_unanswered_first_read_says_so_in_plain_words() {
    for (light, name) in [(false, "dark"), (true, "light")] {
        let daemon = FakeDaemon::new();
        daemon.set_unreachable(Some("connect archcar /tmp/x.sock: connection refused"));
        let builder = Harness::builder().daemon(daemon);
        let mut app = if light { builder.light() } else { builder }.start();
        let Load::Failed(reason) = app.state().inventory.load() else {
            panic!("the read should have failed");
        };
        assert_eq!(reason, strings::connection::NOT_ANSWERING);
        assert!(matches!(app.state().connection, Connection::Lost(_)));
        app.assert_accessible();
        app.snapshot(&format!("connection-unreachable-{name}"));
    }
}
