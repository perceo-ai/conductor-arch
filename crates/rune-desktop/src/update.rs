//! The one place shell-level state changes.
//!
//! Views never mutate state directly: a handler calls [`update`] with a
//! [`Msg`] (or a screen's own `update` with the screen's own message). That
//! keeps every transition in one readable `match`, testable without a window.

use archductor_core::archcar::protocol::ArchcarEvent;

use crate::daemon::inventory::{self, Snapshot};
use crate::daemon::{DaemonError, DaemonId};
use crate::domain::WorkspaceId;
use crate::screens::{self, Screens};
use crate::settings::{Appearance, SaveOutcome, Sighting};
use crate::state::{AppState, Connection, Inventory, InventorySync, Nav, Route};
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
    /// Announcements may have been missed (the window was away, the event
    /// stream had a gap): re-read everything on show.
    Resync,
    /// The person chose another machine. Nothing changes until it answers.
    SwitchMachine(DaemonId),
    /// The selected machine is now this one, by the person's choice here or
    /// through the CLI. Everything on show belongs to the old one.
    MachineChanged {
        daemon: DaemonId,
        label: String,
    },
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
            let daemon = state.daemon.identity();
            state.prefs.view_mut(&daemon).toggle_section(key);
            save_prefs(state);
        }
        Msg::TogglePin(workspace) => toggle_pin(state, &workspace),
        Msg::ClearFilter => state.shell.filter = rune::TextEdit::new(""),
        Msg::Refresh => refresh(state),
        Msg::Connected => connected(state),
        Msg::Disconnected(reason) => state.connection = Connection::Lost(reason),
        Msg::Daemon(event) => daemon_event(state, &event),
        Msg::Resync => resync(state),
        Msg::SwitchMachine(daemon) => switch_machine(state, daemon),
        Msg::MachineChanged { daemon, label } => machine_changed(state, daemon, label),
    }
}

/// The event stream is open. The stream has no replay, so if it was down,
/// whatever was announced meanwhile is gone and only re-reading recovers it.
fn connected(state: &mut AppState) {
    let had_gap = matches!(state.connection, Connection::Lost(_));
    state.connection = Connection::Connected;
    if had_gap {
        resync(state);
    } else {
        refresh(state);
    }
}

fn resync(state: &mut AppState) {
    refresh(state);
    screens::on_resync(state);
}

/// Ask the target to become the selection. The answer comes back as
/// [`Msg::MachineChanged`], or as a notice saying why nothing changed.
fn switch_machine(state: &mut AppState, daemon: DaemonId) {
    state.daemon.clone().run(
        move |transport| {
            transport.select(&daemon)?;
            Ok((daemon, transport.label()))
        },
        |state, outcome| match outcome {
            Ok((daemon, label)) => update(state, Msg::MachineChanged { daemon, label }),
            // The event stream noticed the switch first; it is already done.
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                state.shell.notice = Some(strings::connection::switch_failed(&error.to_string()));
            }
        },
    );
}

/// Start over on another machine. Its workspaces, chats and settings are
/// different ones, so nothing on show survives, and answers still in flight
/// are dropped by the new epoch.
fn machine_changed(state: &mut AppState, daemon: DaemonId, label: String) {
    let leaving = state.daemon.identity();
    if !state.daemon.adopt(daemon, label) {
        return;
    }
    state.inventory = Inventory::default();
    state.sync = InventorySync::default();
    // Unsent messages are kept per machine and outlive the switch.
    let drafts = state.screens.workspace.composer.take_drafts();
    // So are unsaved edits to files.
    let edits = state.screens.workspace.file_tab.park(leaving);
    state.screens = Screens::default();
    state.screens.workspace.composer.put_drafts(drafts);
    let arriving = state.daemon.identity();
    state.screens.workspace.file_tab.unpark(edits, &arriving);
    state.nav = Nav::default();
    state.connection = Connection::Connecting;
    state.shell.notice = None;
    refresh(state);
    screens::on_enter(state);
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
    let daemon = state.daemon.identity();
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
    state
        .prefs
        .daemons
        .learn(&state.daemon.identity(), |workspace| {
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
    crate::shell::sidebar::load_machines(state);
}

fn apply_inventory(state: &mut AppState, result: Result<Snapshot, DaemonError>) {
    // A read from the machine the app has left. A new one is already under
    // way for the machine it is on, so this one changes nothing.
    if matches!(result, Err(DaemonError::Superseded)) {
        return;
    }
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
            crate::shell::sidebar::load_avatars(state);
            if let Some(view) = snapshot.view {
                set_appearance(state, Appearance::from_view(&view));
            }
            state.connection = Connection::Connected;
            // Something changed while this read was in flight, so it may
            // predate a rename or a new workspace. It is good enough to draw,
            // but not to decide that a route is gone: the queued read does
            // that.
            // The order matters: what is remembered is checked first, so a
            // screen restoring from it never reads another daemon's ids; and
            // screens go before routes are dropped, so the workspace screen
            // can move to its other pane instead of losing its place.
            if !state.sync.stale {
                reconcile_prefs(state, &seen);
                screens::on_inventory(state);
                forget_missing_routes(state);
            }
        }
        Err(error) => {
            if error.is_outage() {
                state.connection = Connection::Lost(Some(error.to_string()));
            }
            state.inventory.fail(error.to_string());
        }
    }
    if std::mem::take(&mut state.sync.stale) {
        refresh(state);
    }
}

/// Use a look read from the daemon: the next frame draws in it. It is also
/// remembered on this device, so the next launch opens in it.
fn set_appearance(state: &mut AppState, appearance: Appearance) {
    if state.appearance == appearance {
        return;
    }
    state.prefs.last_appearance = Some(appearance.clone());
    state.appearance = appearance;
    save_prefs(state);
}

/// Put the chosen font families behind Rune's text slots when they differ
/// from the ones in use. Runs at the start of every frame; returns whether
/// anything changed. Sizes need no step here: styles are scaled when drawn.
pub fn sync_fonts(state: &mut AppState, tx: &mut rune::Tx) -> bool {
    let fonts = &state.appearance.fonts;
    if state.fonts_in_use.as_ref() == Some(fonts) {
        return false;
    }
    let (sans, mono) = fonts.slots();
    tx.set_font_families(sans, mono);
    state.fonts_in_use = Some(fonts.clone());
    true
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
    let daemon = state.daemon.identity();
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
