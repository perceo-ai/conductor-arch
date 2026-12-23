//! The one place shell-level state changes.
//!
//! Views never mutate state directly: a handler calls [`update`] with a
//! [`Msg`] (or a screen's own `update` with the screen's own message). That
//! keeps every transition in one readable `match`, testable without a window.

use archductor_core::archcar::protocol::ArchcarEvent;

use crate::daemon::DaemonError;
use crate::daemon::inventory::{self, Snapshot};
use crate::screens;
use crate::settings::Appearance;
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
    /// The window became the active one again.
    WindowFocused,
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
            toggle(&mut state.prefs.collapsed_sections, key);
            save_prefs(state);
        }
        Msg::TogglePin(workspace) => {
            toggle(&mut state.prefs.pinned_workspaces, workspace);
            save_prefs(state);
        }
        Msg::ClearFilter => state.shell.filter = rune::TextEdit::new(""),
        Msg::Refresh => refresh(state),
        Msg::Connected => {
            state.connection = Connection::Connected;
            refresh(state);
            screens::on_resume(state);
        }
        Msg::WindowFocused => {
            refresh(state);
            screens::on_resume(state);
        }
        Msg::Disconnected(reason) => state.connection = Connection::Lost(reason),
        Msg::Daemon(event) => daemon_event(state, &event),
    }
}

/// The app's per-frame hook: hands the frame's clock and `Tx` to the screens.
pub fn poll(state: &mut AppState, clock: f64, tx: &mut rune::Tx) -> bool {
    screens::on_poll(state, clock, tx)
}

fn navigate(state: &mut AppState, route: Route) {
    if *state.nav.current() == route {
        return;
    }
    state.nav.go(route);
    screens::on_enter(state);
}

fn toggle(set: &mut std::collections::BTreeSet<String>, key: String) {
    if !set.remove(&key) {
        set.insert(key);
    }
}

/// Write preferences now. Called after discrete changes and when the app
/// quits. The sidebar pane is read here rather than tracked, because its
/// grip and toggle change it without a message.
pub fn save_prefs(state: &mut AppState) {
    state.prefs.sidebar_open = state.shell.sidebar.is_open();
    state.prefs.sidebar_width = state.shell.sidebar.width();
    state.shell.notice = state
        .prefs_store
        .save(&state.prefs)
        .err()
        .map(|error| strings::shell::prefs_not_saved(&error.to_string()));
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

fn daemon_event(state: &mut AppState, event: &ArchcarEvent) {
    if let ArchcarEvent::WorkspaceRenamed {
        old_name, new_name, ..
    } = event
    {
        state.inventory.rename_workspace(old_name, new_name);
        state.nav.rename_workspace(old_name, new_name);
        if state.prefs.pinned_workspaces.remove(old_name) {
            state.prefs.pinned_workspaces.insert(new_name.clone());
            save_prefs(state);
        }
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
