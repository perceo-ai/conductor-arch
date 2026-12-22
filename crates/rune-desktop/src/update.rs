//! The one place shell-level state changes.
//!
//! Views never mutate state directly: a handler calls [`update`] with a
//! [`Msg`] (or a screen's own `update` with the screen's own message). That
//! keeps every transition in one readable `match`, testable without a window.

use archductor_core::archcar::protocol::ArchcarEvent;

use crate::daemon::DaemonError;
use crate::daemon::inventory::{self, Snapshot};
use crate::domain::WorkspaceId;
use crate::screens;
use crate::settings::{Appearance, SaveOutcome, Sighting};
use crate::state::{AppState, Connection, Route};
use crate::strings;

/// Something that happened at the level of the whole window.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Show a route, adding it to the history.
    Navigate(Route),
    Back,
    Forward,
    ToggleSidebar,
    /// Fold or unfold a sidebar section, by its key.
    ToggleSection(String),
    TogglePin(String),
    /// Empty the sidebar filter.
    ClearFilter,
    /// Re-read the inventory from the daemon.
    Refresh,
    /// The event stream is open.
    Connected,
    /// The event stream closed, with the reason when one is known.
    Disconnected(Option<String>),
    /// The daemon announced something.
    Daemon(Box<ArchcarEvent>),
}

/// A press handler that sends `msg`: `.on_press(send(Msg::Back))`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + 'static {
    move |state| update(state, msg.clone())
}

pub fn update(state: &mut AppState, msg: Msg) {
    match msg {
        Msg::Navigate(route) => navigate(state, route),
        Msg::Back => {
            state.nav.back();
            screens::on_enter(state);
        }
        Msg::Forward => {
            state.nav.forward();
            screens::on_enter(state);
        }
        Msg::ToggleSidebar => {
            state.shell.sidebar.toggle();
            save_prefs(state);
        }
        Msg::ToggleSection(key) => {
            let daemon = state.daemon.id();
            state.prefs.view_mut(&daemon).toggle_section(key);
            save_prefs(state);
        }
        Msg::TogglePin(workspace) => toggle_pin(state, &workspace),
        Msg::ClearFilter => state.shell.filter = rune::TextEdit::new(""),
        Msg::Refresh => refresh(state),
        Msg::Connected => {
            state.connection = Connection::Connected;
            refresh(state);
        }
        Msg::Disconnected(reason) => state.connection = Connection::Lost(reason),
        Msg::Daemon(event) => daemon_event(state, &event),
    }
}

fn navigate(state: &mut AppState, route: Route) {
    if *state.nav.current() == route {
        return;
    }
    state.nav.go(route);
    screens::on_enter(state);
}

/// Pins are kept by workspace id, so a rename cannot lose one. A name the
/// inventory does not know has nothing to pin.
fn toggle_pin(state: &mut AppState, workspace: &str) {
    let Some(id) = state.inventory.workspace(workspace).map(|facts| facts.id) else {
        return;
    };
    let daemon = state.daemon.id();
    state.prefs.view_mut(&daemon).toggle_pin(id);
    save_prefs(state);
}

/// Save preferences after a change. Returns at once: the file is written a
/// moment later, off this thread, once however many changes arrive in that
/// moment. A failure shows up as the shell's notice.
pub fn save_prefs(state: &mut AppState) {
    read_prefs_from_the_window(state);
    let ui = state.daemon.clone();
    state.prefs_store.save_soon(&state.prefs, move |outcome| {
        ui.apply(move |state| show_save_outcome(state, outcome));
    });
}

/// Save preferences before returning. For quitting, when "a moment later"
/// never comes.
pub fn flush_prefs(state: &mut AppState) {
    read_prefs_from_the_window(state);
    let outcome = state.prefs_store.save_now(&state.prefs);
    show_save_outcome(state, outcome);
}

/// What is saved but not tracked message by message. The sidebar pane is
/// read here because its grip and toggle change it without a message. And
/// each workspace something was just remembered about gets its folder noted,
/// so its id can be told from the same id on a later workspace.
fn read_prefs_from_the_window(state: &mut AppState) {
    state.prefs.window.sidebar_open = state.shell.sidebar.is_open();
    state.prefs.window.sidebar_width = state.shell.sidebar.width();
    let listed = state.inventory.workspaces();
    state.prefs.daemons.learn(&state.daemon.id(), |workspace| {
        let facts = listed.iter().find(|facts| facts.id == workspace)?;
        Some(facts.path.as_str())
    });
}

fn show_save_outcome(state: &mut AppState, outcome: SaveOutcome) {
    match outcome {
        SaveOutcome::Saved => {}
        // The notice on screen was the failure this save just got past.
        SaveOutcome::Recovered => state.shell.notice = None,
        SaveOutcome::Failed(error) => {
            state.shell.notice = Some(strings::prefs::not_saved(&error.to_string()));
        }
    }
}

/// Ask for a fresh inventory. Reads never overlap: a request that arrives
/// while one is in flight is remembered and runs once, after it.
fn refresh(state: &mut AppState) {
    if state.sync.in_flight {
        state.sync.stale = true;
        return;
    }
    state.sync.in_flight = true;
    state.daemon.clone().run(inventory::read, apply_inventory);
}

fn apply_inventory(state: &mut AppState, result: Result<Snapshot, DaemonError>) {
    state.sync.in_flight = false;
    match result {
        Ok(snapshot) => {
            let seen = Sighting::now(
                snapshot.daemon_self_id,
                snapshot
                    .workspaces
                    .iter()
                    .map(|workspace| (WorkspaceId(workspace.id), workspace.path.clone()))
                    .collect(),
            );
            state.inventory.set_repositories(snapshot.repositories);
            state.inventory.set_workspaces(snapshot.workspaces);
            state.inventory.set_archductors(snapshot.archductors);
            if let Some(view) = snapshot.view {
                state.appearance = Appearance::from_view(&view);
            }
            state.connection = Connection::Connected;
            // Something changed while this read was in flight, so it may
            // predate a rename or a new workspace. It is good enough to draw,
            // but not to decide that a route is gone: the queued read does
            // that.
            if !state.sync.stale {
                forget_missing_routes(state);
                reconcile_prefs(state, &seen);
            }
        }
        Err(error) => {
            if matches!(error, DaemonError::Unreachable(_)) {
                state.connection = Connection::Lost(Some(error.to_string()));
            }
            state.inventory.fail(error.to_string());
        }
    }
    if std::mem::take(&mut state.sync.stale) {
        refresh(state);
    }
}

/// A deleted workspace or Archductor must not stay on screen or in history.
fn forget_missing_routes(state: &mut AppState) {
    let inventory = &state.inventory;
    state.nav.retain(|route| match route {
        Route::Workspace { name } => inventory.workspace(name).is_some(),
        Route::Archductor { id } => inventory.archductor(*id).is_some(),
        _ => true,
    });
}

/// Check what is remembered about this daemon against what it just said: a
/// workspace id given to another workspace, or another daemon behind the
/// same connection, must not inherit a pin, a layout choice or a last chat.
/// Only a read that is known to be current may decide.
fn reconcile_prefs(state: &mut AppState, seen: &Sighting) {
    let daemon = state.daemon.id();
    if state.prefs.daemons.reconcile(&daemon, seen) {
        save_prefs(state);
    }
}

fn daemon_event(state: &mut AppState, event: &ArchcarEvent) {
    if let ArchcarEvent::WorkspaceRenamed {
        old_name, new_name, ..
    } = event
    {
        state.inventory.rename_workspace(old_name, new_name);
        state.nav.rename_workspace(old_name, new_name);
        // Nothing to do for preferences: they are keyed by workspace id,
        // which a rename does not change.
    }
    if changes_inventory(event) {
        refresh(state);
    }
    screens::on_daemon_event(state, event);
}

/// Events after which a list the shell shows may be different. Reads are
/// coalesced, so erring on the side of re-reading is cheap.
const fn changes_inventory(event: &ArchcarEvent) -> bool {
    matches!(
        event,
        ArchcarEvent::InventoryChanged { .. }
            | ArchcarEvent::ArchductorsChanged { .. }
            | ArchcarEvent::WorkspaceRenamed { .. }
            | ArchcarEvent::WorkspaceGitChanged { .. }
            | ArchcarEvent::SessionStarted { .. }
            | ArchcarEvent::SessionExited { .. }
            | ArchcarEvent::TurnCompleted { .. }
            | ArchcarEvent::ProviderInteractionRequested { .. }
            | ArchcarEvent::ProviderInteractionResolved { .. }
    )
}
