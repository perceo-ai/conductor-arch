//! The inventory is three lists read apart: what each one holds up, and
//! which of them an event sends for again.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};

use super::{Msg, apply_archductors, apply_workspaces, update};
use crate::daemon::{DaemonError, DaemonId};
use crate::screens::workspace::workbench::{self, model::PanelId};
use crate::state::{Connection, List, Load, Route};
use crate::testing::{Harness, fixtures};

fn on_first_workspace() -> Harness {
    Harness::builder()
        .route(Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        })
        .start()
}

/// The inventory reads sent after the first `skip` requests, in order.
fn reads(app: &Harness, skip: usize) -> Vec<&'static str> {
    let sent = app.daemon.requests().into_iter().skip(skip);
    sent.filter_map(|request| match request {
        ArchcarRequest::ListWorkspaces => Some("workspaces"),
        ArchcarRequest::ListRepositories => Some("repositories"),
        ArchcarRequest::ListArchductors {} => Some("archductors"),
        ArchcarRequest::GetSettingsSource { .. } => Some("look"),
        ArchcarRequest::ListChatThreads { .. } => Some("chats"),
        _ => None,
    })
    .collect()
}

fn turn_completed() -> ArchcarEvent {
    ArchcarEvent::TurnCompleted {
        session_id: 1,
        thread_id: 1,
        status: None,
        duration_ms: None,
    }
}

#[test]
fn a_workspace_pane_opens_on_the_workspaces_alone() {
    let mut app = on_first_workspace();
    let first = app
        .state()
        .inventory
        .workspace(fixtures::FIRST_WORKSPACE)
        .map(|facts| facts.id);
    let first = first.expect("the fixture workspace");
    // Start over as on a fresh launch, with every answer held back.
    app.change(|state| {
        state.daemon.park();
        update(
            state,
            Msg::MachineChanged {
                daemon: DaemonId::Saved("devbox".into()),
                label: "Devbox".into(),
            },
        );
        update(
            state,
            Msg::Navigate(Route::Workspace {
                name: fixtures::FIRST_WORKSPACE.to_owned(),
            }),
        );
    });
    let panes = |app: &Harness| {
        let state = app.state();
        state
            .prefs
            .view(&state.daemon.identity())
            .panes
            .workspaces
            .clone()
    };
    assert!(panes(&app).is_empty(), "nothing is known yet");

    // The first request out is the workspaces. Its answer alone is enough.
    assert!(app.state().daemon.release_oldest());
    app.settle();
    let state = app.state();
    assert!(state.inventory.has(List::Workspaces));
    assert!(!state.inventory.has(List::Repositories));
    assert!(!state.inventory.has(List::Archductors));
    assert!(
        state.sync.archductors.in_flight,
        "the slow list is still out"
    );
    assert_eq!(panes(&app), [first], "and the pane is open without it");
    assert_eq!(
        *state.inventory.load(),
        Load::Pending,
        "screens that need every list still wait for every list"
    );
    assert_eq!(state.connection, Connection::Connected);

    while app.state().daemon.release_oldest() {}
    app.settle();
    assert_eq!(*app.state().inventory.load(), Load::Ready);
}

#[test]
fn a_finished_turn_reads_the_workspaces_and_no_other_list() {
    let mut app = Harness::new();
    let before = app.daemon.requests().len();
    app.emit(turn_completed());
    assert_eq!(reads(&app, before), ["workspaces"]);
}

#[test]
fn a_changed_archductor_reads_the_archductors_and_nothing_about_a_workspace() {
    let mut app = on_first_workspace();
    let before = app.daemon.requests().len();
    app.emit(ArchcarEvent::ArchductorsChanged {});
    assert_eq!(
        reads(&app, before),
        ["archductors"],
        "not the chats of the open pane either"
    );
}

#[test]
fn a_workspace_added_or_removed_reads_every_list_but_not_the_look() {
    let mut app = Harness::new();
    for scope in ["workspaces", "repositories"] {
        let before = app.daemon.requests().len();
        app.emit(ArchcarEvent::InventoryChanged {
            scope: scope.to_owned(),
            workspace: None,
            repository: None,
        });
        assert_eq!(
            reads(&app, before),
            ["workspaces", "repositories", "archductors"],
            "{scope}"
        );
    }
}

#[test]
fn one_workspaces_git_state_moving_reads_the_workspaces_alone() {
    let mut app = Harness::new();
    let before = app.daemon.requests().len();
    app.emit(ArchcarEvent::InventoryChanged {
        scope: "workspace".to_owned(),
        workspace: Some(fixtures::FIRST_WORKSPACE.to_owned()),
        repository: None,
    });
    assert_eq!(reads(&app, before), ["workspaces"]);
}

#[test]
fn a_burst_of_events_reads_a_list_once_more_however_many_arrive() {
    let mut app = Harness::new();
    let before = app.daemon.requests().len();
    app.change(|state| {
        state.daemon.park();
        for _ in 0..10 {
            update(state, Msg::Daemon(Box::new(turn_completed())));
        }
    });
    // Each answer lands on the next frame, and may send the read that was
    // asked for behind it.
    loop {
        let released = app.state().daemon.release_oldest();
        app.settle();
        if !released {
            break;
        }
    }
    let lists = reads(&app, before);
    assert_eq!(
        lists,
        ["workspaces", "workspaces"],
        "one in flight, one after it"
    );
}

#[test]
fn a_slow_list_beside_the_workspaces_is_not_a_lost_connection() {
    let mut app = on_first_workspace();
    let listed = app.state().inventory.workspaces().len();
    app.change(|state| apply_archductors(state, Err(DaemonError::TimedOut)));
    let state = app.state();
    assert_eq!(state.connection, Connection::Connected);
    assert_eq!(
        state.inventory.workspaces().len(),
        listed,
        "what was read stays"
    );
    assert!(matches!(state.inventory.load(), Load::Failed(_)));
    assert_eq!(state.inventory.workspaces_unreadable(), None);
    assert_eq!(
        *state.nav.current(),
        Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned()
        }
    );

    // The next good read of that list clears it.
    app.change(|state| apply_archductors(state, Ok(Vec::new())));
    assert_eq!(*app.state().inventory.load(), Load::Ready);
}

#[test]
fn an_archductor_page_is_not_closed_by_a_read_of_the_workspaces() {
    let mut app = Harness::new();
    let route = Route::Archductor {
        id: fixtures::FIRST_ARCHDUCTOR,
    };
    app.dispatch(Msg::Navigate(route.clone()));
    // The Archductor list in hand is a read behind: it is not the one to ask.
    app.change(|state| state.inventory.set_archductors(Vec::new()));
    app.emit(turn_completed());
    assert_eq!(*app.state().nav.current(), route);
    // Its own list is.
    app.daemon
        .update_inventory(|inventory| inventory.archductors.clear());
    app.emit(ArchcarEvent::ArchductorsChanged {});
    assert_ne!(*app.state().nav.current(), route);
}

#[test]
fn a_chat_list_being_read_is_waited_for_not_asked_for_again() {
    let mut app = on_first_workspace();
    let before = app.daemon.requests().len();
    // Five reads of the workspaces land while the pane's chats are out, as
    // five agents finishing a turn on a slow daemon would have it.
    app.change(|state| {
        state.daemon.park();
        for _ in 0..5 {
            crate::screens::on_inventory(state);
        }
    });
    loop {
        let released = app.state().daemon.release_oldest();
        app.settle();
        if !released {
            break;
        }
    }
    let chats = reads(&app, before)
        .into_iter()
        .filter(|read| *read == "chats")
        .count();
    assert_eq!(
        chats, 2,
        "the one that was out, and one after it for the rest"
    );
}

#[test]
fn a_list_that_failed_does_not_make_the_ones_still_out_look_empty() {
    let mut inventory = crate::state::Inventory::default();
    inventory.fail(List::Archductors, "too slow".to_owned());
    assert_eq!(
        *inventory.load(),
        Load::Pending,
        "two lists have yet to answer"
    );
    inventory.set_workspaces(Vec::new());
    inventory.set_repositories(Vec::new());
    assert_eq!(*inventory.load(), Load::Failed("too slow".to_owned()));
}

#[test]
fn a_slower_list_answering_does_not_hide_that_the_workspaces_failed() {
    let mut app = Harness::new();
    app.change(|state| {
        apply_workspaces(state, Err(DaemonError::TimedOut));
        apply_archductors(state, Ok(Vec::new()));
    });
    assert!(
        matches!(app.state().connection, Connection::Lost(_)),
        "only the list that failed can say the daemon is back"
    );
    app.change(|state| apply_workspaces(state, Ok(Vec::new())));
    assert_eq!(app.state().connection, Connection::Connected);
}

/// Whether the screens read again what they show, after the first `skip`
/// requests: what only a resync asks for, not a read of the lists.
fn screens_read_again(app: &Harness, skip: usize) -> bool {
    let (closed, files) = resync_reads(app, skip);
    closed && files
}

/// Which of the reads only a resync asks for were sent after the first
/// `skip` requests: the closed chats, and the workspace's files. Each on
/// its own, so a test can tell that neither was sent from that not both
/// were.
fn resync_reads(app: &Harness, skip: usize) -> (bool, bool) {
    let sent: Vec<_> = app.daemon.requests().into_iter().skip(skip).collect();
    let closed =
        |request: &ArchcarRequest| matches!(request, ArchcarRequest::ListClosedChatThreads { .. });
    let files =
        |request: &ArchcarRequest| matches!(request, ArchcarRequest::ListWorkspaceFiles { .. });
    (sent.iter().any(closed), sent.iter().any(files))
}

/// Every request sent after the first `skip`, for a failure to show.
fn sent_after(app: &Harness, skip: usize) -> Vec<ArchcarRequest> {
    app.daemon.requests().into_iter().skip(skip).collect()
}

#[test]
fn the_stream_coming_back_after_the_workspaces_failed_reads_what_is_open_again() {
    let mut app = on_first_workspace();
    // The file list is read only while something shows it.
    app.change(|state| {
        workbench::update(state, workbench::Msg::Activate(PanelId::Files));
    });
    // Back with no gap: the lists are read, and nothing more.
    let before = app.daemon.requests().len();
    app.dispatch(Msg::Connected);
    let (closed, files) = resync_reads(&app, before);
    assert!(
        !closed,
        "the closed chats are not read again: {:?}",
        sent_after(&app, before)
    );
    assert!(
        !files,
        "the workspace's files are not read again: {:?}",
        sent_after(&app, before)
    );

    app.change(|state| {
        apply_workspaces(state, Err(DaemonError::TimedOut));
        apply_archductors(state, Ok(Vec::new()));
    });
    assert!(matches!(app.state().connection, Connection::Lost(_)));
    // Events may have been missed meanwhile, so the screens read again
    // what they show, and not only the lists.
    let before = app.daemon.requests().len();
    app.dispatch(Msg::Connected);
    assert_eq!(app.state().connection, Connection::Connected);
    assert!(
        screens_read_again(&app, before),
        "the open pane is read again: {:?}",
        sent_after(&app, before)
    );
}
