//! The one place shell-level state changes.
//!
//! Views never mutate state directly: a handler calls [`update`] with a
//! [`Msg`] (or a screen's own `update` with the screen's own message). That
//! keeps every transition in one readable `match`, testable without a window.

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRepositorySummary, ArchcarWorkspaceSummary,
};
use archductor_core::archductors::Archductor;
use archductor_core::settings::ViewSettings;

use crate::daemon::inventory;
use crate::daemon::{DaemonError, DaemonId};
use crate::screens::{self, Screens};
use crate::settings::{Appearance, SaveOutcome, Sighting};
use crate::state::{AppState, Connection, Inventory, InventorySync, List, Nav, Route};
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
    screens::workspace::chat::keep_places(state, &leaving);
    // Unsent messages are kept per machine and outlive the switch.
    screens::workspace::composer::collect(state);
    let mut drafts = state.screens.workspace.composer.take_drafts(&leaving);
    drafts.forget_answers();
    // So are unsaved edits to files.
    let edits = state.screens.workspace.file_tab.park(leaving);
    state.screens = Screens::default();
    let arriving = state.daemon.identity();
    state
        .screens
        .workspace
        .composer
        .put_drafts(drafts, &arriving);
    state.screens.workspace.file_tab.unpark(edits, &arriving);
    state.nav = Nav::default();
    state.connection = Connection::Connecting;
    state.shell.notice = None;
    // Selected rows are kept by id, and another machine reuses the ids.
    crate::shell::sidebar::clear_selection(state);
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
/// read here because its grip and toggle change it without a message. So are
/// unsent messages, which change with every key, and where each chat is being
/// read. And
/// each workspace something was just remembered about gets its folder noted,
/// so its id can be told from the same id on a later workspace.
fn read_prefs_from_the_window(state: &mut AppState) {
    state.prefs.window.sidebar_open = state.shell.sidebar.is_open();
    state.prefs.window.sidebar_width = state.shell.sidebar.width();
    screens::workspace::composer::collect(state);
    let daemon = state.daemon.identity();
    screens::workspace::chat::keep_places(state, &daemon);
    let listed = state.inventory.workspaces();
    state.prefs.daemons.learn(&daemon, |workspace| {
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

/// Ask for a fresh inventory: every list, and the look.
///
/// Each list is a request of its own. They used to go out one after
/// another as a single read, so a workspace pane could not open until the
/// slowest list (the Archductors) had answered.
fn refresh(state: &mut AppState) {
    // In this order on purpose: panes wait for the workspaces alone.
    for list in List::ALL {
        refresh_list(state, list);
    }
    refresh_look(state);
    crate::shell::sidebar::load_machines(state);
}

/// Ask for one list again. Reads of a list never overlap: a request that
/// arrives while one is in flight is remembered and runs once, after it.
fn refresh_list(state: &mut AppState, list: List) {
    let sync = state.sync.list(list);
    if sync.in_flight {
        sync.stale = true;
        return;
    }
    sync.in_flight = true;
    let daemon = state.daemon.clone();
    match list {
        List::Workspaces => daemon.run(inventory::workspaces, apply_workspaces),
        List::Repositories => daemon.run(inventory::repositories, apply_repositories),
        List::Archductors => daemon.run(inventory::archductors, apply_archductors),
    }
}

/// A read of `list` came back. Returns what it read, when it read anything
/// this app can use; otherwise the failure is recorded and there is nothing
/// more for the caller to do.
fn landed<T>(state: &mut AppState, list: List, result: Result<T, DaemonError>) -> Option<T> {
    let error = match result {
        // A read from the machine the app has left. A new one is already
        // under way for the machine it is on, so this one changes nothing.
        Err(DaemonError::Superseded) => return None,
        Ok(value) => {
            state.sync.list(list).in_flight = false;
            // The workspaces are the list that says whether the daemon is
            // there, well or badly. A slower list answering after they
            // failed must not hide that.
            if list == List::Workspaces {
                state.connection = Connection::Connected;
            }
            return Some(value);
        }
        Err(error) => error,
    };
    state.sync.list(list).in_flight = false;
    // One of the other lists timing out beside it is slowness, not an
    // outage.
    if list == List::Workspaces && error.is_outage() {
        state.connection = Connection::Lost(Some(error.to_string()));
    }
    state.inventory.fail(list, error.to_string());
    read_again_if_asked(state, list);
    None
}

/// Run the read that was asked for while this one was in flight.
fn read_again_if_asked(state: &mut AppState, list: List) {
    if std::mem::take(&mut state.sync.list(list).stale) {
        refresh_list(state, list);
    }
}

fn apply_workspaces(
    state: &mut AppState,
    result: Result<Vec<ArchcarWorkspaceSummary>, DaemonError>,
) {
    let Some(workspaces) = landed(state, List::Workspaces, result) else {
        return;
    };
    state.inventory.set_workspaces(workspaces);
    screens::workspace::chat_tabs::sync_agents_at_work(state);
    // Something changed while this read was in flight, so it may predate a
    // rename or a new workspace. It is good enough to draw, but not to
    // decide that a route is gone: the queued read does that.
    // The order matters: what is remembered is checked first, so a screen
    // restoring from it never reads another daemon's ids; and screens go
    // before routes are dropped, so the workspace screen can move to its
    // other pane instead of losing its place.
    if !state.sync.workspaces.stale {
        reconcile_prefs(state);
        screens::on_inventory(state);
        forget_missing_routes(state, List::Workspaces);
    }
    read_again_if_asked(state, List::Workspaces);
}

fn apply_repositories(
    state: &mut AppState,
    result: Result<(Vec<ArchcarRepositorySummary>, Option<String>), DaemonError>,
) {
    let Some((repositories, instance)) = landed(state, List::Repositories, result) else {
        return;
    };
    state.inventory.set_repositories(repositories);
    crate::shell::sidebar::load_avatars(state);
    let identified = instance.is_some();
    let news = identified && instance != state.sync.instance;
    state.sync.instance = instance;
    // The daemon just said which daemon it is. The workspaces do not wait
    // for that: what is remembered was checked against them alone, which
    // catches an id given to another workspace, and panes were put back.
    if news && state.inventory.has(List::Workspaces) {
        // Its data was replaced by a daemon with the same ids in the same
        // folders, and the app reopened a workspace by itself on the
        // strength of what it remembered: that is not where the person
        // left off. A workspace they went to themselves stays on show.
        let reopened =
            remembered_for_another_daemon(state) && screens::workspace::reopened_unasked(state);
        if reopened {
            reconcile_prefs(state);
            start_over(state);
        } else if !state.sync.workspaces.stale && reconcile_prefs(state) {
            screens::on_inventory(state);
        }
    }
    // Whatever was reopened has now been checked against the daemon that
    // answers. From here on it is simply where the person is. An answer
    // that does not say which daemon it is checked nothing: what was
    // reopened stays to be checked by the next one that does.
    if identified {
        state.screens.workspace.reopened = None;
    }
    read_again_if_asked(state, List::Repositories);
}

/// Whether what is remembered about this connection was remembered about a
/// daemon other than the one that just named itself.
fn remembered_for_another_daemon(state: &AppState) -> bool {
    let remembered = state.prefs.view(&state.daemon.identity()).instance();
    remembered.is_some_and(|ours| Some(ours) != state.sync.instance.as_deref())
}

/// Close everything that is open and go back to where the app starts, on
/// the daemon it is already on. For when what is open was opened from what
/// was remembered about another daemon. The lists stay: they are this
/// daemon's own.
fn start_over(state: &mut AppState) {
    let daemon = state.daemon.identity();
    // As on a switch of machine: unsent messages and unsaved edits are the
    // person's, and are not lost with the screens.
    let drafts = state.screens.workspace.composer.take_drafts(&daemon);
    let edits = state.screens.workspace.file_tab.park(daemon.clone());
    state.screens = Screens::default();
    state.screens.workspace.composer.put_drafts(drafts, &daemon);
    state.screens.workspace.file_tab.unpark(edits, &daemon);
    state.nav = Nav::default();
    screens::on_inventory(state);
    screens::on_archductors(state);
    screens::on_enter(state);
}

fn apply_archductors(state: &mut AppState, result: Result<Vec<Archductor>, DaemonError>) {
    let Some(archductors) = landed(state, List::Archductors, result) else {
        return;
    };
    state.inventory.set_archductors(archductors);
    if !state.sync.archductors.stale {
        screens::on_archductors(state);
        forget_missing_routes(state, List::Archductors);
    }
    read_again_if_asked(state, List::Archductors);
}

/// Ask for the saved look again, one read at a time like the lists.
fn refresh_look(state: &mut AppState) {
    let sync = &mut state.sync.look;
    if sync.in_flight {
        sync.stale = true;
        return;
    }
    sync.in_flight = true;
    state
        .daemon
        .clone()
        .run(|transport| Ok(inventory::look(transport)), apply_look);
}

fn apply_look(state: &mut AppState, result: Result<Option<ViewSettings>, DaemonError>) {
    if matches!(result, Err(DaemonError::Superseded)) {
        return;
    }
    state.sync.look.in_flight = false;
    // A look that could not be read leaves the current one.
    if let Ok(Some(view)) = result {
        set_appearance(state, Appearance::from_view(&view));
    }
    if std::mem::take(&mut state.sync.look.stale) {
        refresh_look(state);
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
/// Only routes into `list` are checked, against the read of it that just
/// landed: the other list may be a read behind.
fn forget_missing_routes(state: &mut AppState, list: List) {
    let inventory = &state.inventory;
    state.nav.retain(|route| match (route, list) {
        (Route::Workspace { name }, List::Workspaces) => inventory.workspace(name).is_some(),
        (Route::Archductor { id }, List::Archductors) => inventory.archductor(*id).is_some(),
        _ => true,
    });
}

/// Check what is remembered about this daemon against what it says now: a
/// workspace id given to another workspace, or another daemon behind the
/// same connection, must not inherit a pin, a layout choice or a last chat.
/// Only a read that is known to be current may decide. Returns whether
/// anything remembered was dropped or changed.
fn reconcile_prefs(state: &mut AppState) -> bool {
    let seen = Sighting::now(
        state.sync.instance.clone(),
        state
            .inventory
            .workspaces()
            .iter()
            .map(|workspace| (workspace.id, workspace.path.clone()))
            .collect(),
    );
    let daemon = state.daemon.identity();
    // What is typed is checked with the rest.
    screens::workspace::composer::collect(state);
    let before = state.prefs.view(&daemon).instance().map(str::to_owned);
    let changed = state.prefs.daemons.reconcile(&daemon, &seen);
    if changed {
        // Another daemon behind the connection keeps what was typed since:
        // see `start_over`.
        if state.prefs.view(&daemon).instance() == before.as_deref() {
            screens::workspace::composer::drop_forgotten(state);
        } else if before.is_some() {
            screens::workspace::chat::forget_places(state);
        }
        save_prefs(state);
    }
    changed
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
    let lists = lists_changed_by(event);
    for list in lists {
        refresh_list(state, *list);
    }
    if !lists.is_empty() {
        crate::shell::sidebar::load_machines(state);
    }
    screens::on_daemon_event(state, event);
}

/// What the daemon calls a change to one workspace's git state: its branch,
/// its counts, its pull request. Its row moves and nothing else does.
const ONE_WORKSPACE: &str = "workspace";

/// The lists that may be different after an event. Reads are coalesced, so
/// erring on the side of re-reading a list is cheap; re-reading every list
/// for every event is not, on a daemon with much to list.
fn lists_changed_by(event: &ArchcarEvent) -> &'static [List] {
    match event {
        ArchcarEvent::InventoryChanged { scope, .. } if scope == ONE_WORKSPACE => {
            &[List::Workspaces]
        }
        // Something was added, removed or renamed. A repository counts its
        // workspaces and an Archductor names the ones it watches, so every
        // list may have moved.
        ArchcarEvent::InventoryChanged { .. } | ArchcarEvent::WorkspaceRenamed { .. } => &List::ALL,
        ArchcarEvent::ArchductorsChanged { .. } => &[List::Archductors],
        // What an agent is doing shows on its workspace's row.
        ArchcarEvent::WorkspaceGitChanged { .. }
        | ArchcarEvent::SessionStarted { .. }
        | ArchcarEvent::SessionExited { .. }
        | ArchcarEvent::TurnCompleted { .. }
        | ArchcarEvent::ProviderInteractionRequested { .. }
        | ArchcarEvent::ProviderInteractionResolved { .. } => &[List::Workspaces],
        _ => &[],
    }
}

#[cfg(test)]
mod tests;
