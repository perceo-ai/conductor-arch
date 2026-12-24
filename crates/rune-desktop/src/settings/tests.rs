//! Preferences in the running app: what is remembered, for which daemon,
//! and what survives a restart. The file format has its own tests beside
//! each type; these run the whole app against the fake daemon.

use std::path::{Path, PathBuf};

use archductor_core::archcar::protocol::ArchcarEvent;

use super::{DaemonView, PrefsStore};
use crate::daemon::DaemonId;
use crate::domain::{ChatId, LayoutPresetId, WorkspaceId};
use crate::state::{AppState, Route};
use crate::strings;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::{Msg, flush_prefs, save_prefs};

/// `daemon-logs` in the fixture inventory.
const DAEMON_LOGS: WorkspaceId = WorkspaceId(3);

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("archductor-rune-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("prefs.json")
}

/// The app on the fixtures, keeping preferences in `path`. Starting a second
/// one on the same path is a restart.
fn app_on(path: &Path, daemon: &FakeDaemon) -> Harness {
    Harness::builder()
        .daemon(daemon.clone())
        .prefs(PrefsStore::file_without_timer(path.to_owned()))
        .start()
}

fn quit(mut app: Harness) {
    app.change(flush_prefs);
}

fn local(app: &Harness) -> &DaemonView {
    app.state().prefs.view(&DaemonId::Local)
}

/// Whether the sidebar lists `workspace` first. A pinned workspace leads its
/// repository, and `conductor`, the first repository, otherwise starts with
/// `payments-retry`.
fn leads_the_sidebar(app: &Harness, workspace: &str) -> bool {
    let first = app
        .keys()
        .into_iter()
        .find(|key| key.starts_with("workspace-"));
    first.is_some_and(|key| key == format!("workspace-{workspace}"))
}

fn rename(daemon: &FakeDaemon, old_name: &str, new_name: &str) {
    daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == old_name {
                new_name.clone_into(&mut workspace.name);
            }
        }
    });
}

/// Remember a pin, a layout and a last chat for `daemon-logs`.
fn remember_daemon_logs(state: &mut AppState) {
    let view = state.prefs.view_mut(&DaemonId::Local);
    view.toggle_pin(DAEMON_LOGS);
    view.layout_presets
        .insert(DAEMON_LOGS, LayoutPresetId("review".into()));
    view.last_chats.insert(DAEMON_LOGS, ChatId(41));
    save_prefs(state);
}

fn assert_daemon_logs_remembered(app: &Harness) {
    let view = local(app);
    assert!(view.pinned_workspaces.contains(&DAEMON_LOGS));
    assert_eq!(
        view.layout_presets.get(&DAEMON_LOGS),
        Some(&LayoutPresetId("review".into()))
    );
    assert_eq!(view.last_chats.get(&DAEMON_LOGS), Some(&ChatId(41)));
}

#[test]
fn a_rename_keeps_the_pin_the_layout_and_the_last_chat() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = Harness::builder().daemon(daemon.clone()).start();
    app.change(remember_daemon_logs);

    rename(&daemon, "daemon-logs", "daemon-journal");
    app.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: "daemon-logs".into(),
        new_name: "daemon-journal".into(),
    });

    assert_daemon_logs_remembered(&app);
    assert!(leads_the_sidebar(&app, "daemon-journal"));
    assert!(!app.has("workspace-daemon-logs"));
}

#[test]
fn a_rename_while_the_app_was_closed_keeps_them_too() {
    let path = scratch("rename-closed");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = app_on(&path, &daemon);
    app.change(remember_daemon_logs);
    quit(app);

    // No event reaches an app that is not running.
    rename(&daemon, "daemon-logs", "daemon-journal");

    let app = app_on(&path, &daemon);
    assert_daemon_logs_remembered(&app);
    assert!(leads_the_sidebar(&app, "daemon-journal"));
}

#[test]
fn what_the_sidebar_remembers_survives_a_restart() {
    let path = scratch("restart");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = app_on(&path, &daemon);
    app.dispatch(Msg::TogglePin("daemon-logs".into()));
    app.dispatch(Msg::ToggleSection("repository-storefront".into()));
    app.dispatch(Msg::ToggleSidebar);
    quit(app);

    let app = app_on(&path, &daemon);
    assert!(local(&app).pinned_workspaces.contains(&DAEMON_LOGS));
    assert!(
        local(&app)
            .collapsed_sections
            .contains("repository-storefront")
    );
    assert!(!app.state().prefs.window.sidebar_open);
    assert!(!app.state().shell.sidebar.is_open());
    assert_eq!(app.state().shell.notice, None);
}

#[test]
fn a_pin_belongs_to_the_daemon_it_was_made_on() {
    let path = scratch("per-daemon");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = app_on(&path, &daemon);
    app.dispatch(Msg::TogglePin("daemon-logs".into()));
    assert!(local(&app).pinned_workspaces.contains(&DAEMON_LOGS));
    quit(app);

    // Another daemon that happens to have a workspace with the same id and
    // the same name.
    let devbox = DaemonId::Saved("devbox".into());
    daemon.set_identity(devbox.clone());
    let mut app = app_on(&path, &daemon);
    assert!(app.state().prefs.view(&devbox).is_empty());
    app.dispatch(Msg::TogglePin("sidebar-polish".into()));
    quit(app);

    daemon.set_identity(DaemonId::Local);
    let app = app_on(&path, &daemon);
    assert_eq!(
        local(&app).pinned_workspaces.iter().collect::<Vec<_>>(),
        [&DAEMON_LOGS],
        "the pin made on the other daemon did not come along"
    );
    assert_eq!(
        app.state().prefs.view(&devbox).pinned_workspaces.len(),
        1,
        "and it is still there for when that daemon is back"
    );
}

#[test]
fn switching_machine_in_the_app_switches_what_is_remembered() {
    let mut app = Harness::new();
    app.dispatch(Msg::TogglePin("daemon-logs".into()));
    assert!(leads_the_sidebar(&app, "daemon-logs"));

    let devbox = DaemonId::Saved("devbox".into());
    app.dispatch(Msg::SwitchMachine(devbox.clone()));
    assert_eq!(app.state().daemon.identity(), devbox);
    assert!(
        leads_the_sidebar(&app, fixtures::FIRST_WORKSPACE),
        "the other machine's workspace 3 is not pinned"
    );

    app.dispatch(Msg::SwitchMachine(DaemonId::Local));
    assert!(leads_the_sidebar(&app, "daemon-logs"));
}

fn delete(daemon: &FakeDaemon, name: &str) {
    daemon.update_inventory(|inventory| {
        inventory
            .workspaces
            .retain(|workspace| workspace.name != name);
    });
}

/// The daemon gives a freed id to the next workspace it makes.
/// A workspace was added or removed, as the daemon announces it.
fn workspaces_changed() -> ArchcarEvent {
    ArchcarEvent::InventoryChanged {
        scope: "workspaces".to_owned(),
        workspace: None,
        repository: None,
    }
}

fn create_with_the_id_of_daemon_logs(daemon: &FakeDaemon, name: &str) {
    daemon.update_inventory(|inventory| {
        inventory
            .workspaces
            .push(fixtures::workspace(DAEMON_LOGS.0, name, "conductor"));
    });
}

#[test]
fn a_new_workspace_with_a_deleted_ones_id_does_not_inherit() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = Harness::builder().daemon(daemon.clone()).start();
    app.change(remember_daemon_logs);

    delete(&daemon, "daemon-logs");
    app.emit(workspaces_changed());
    create_with_the_id_of_daemon_logs(&daemon, "brand-new");
    app.emit(workspaces_changed());

    assert!(app.has("workspace-brand-new"));
    assert!(local(&app).is_empty());
    assert!(leads_the_sidebar(&app, fixtures::FIRST_WORKSPACE));
}

#[test]
fn the_same_holds_when_it_happened_while_the_app_was_closed() {
    let path = scratch("reuse-closed");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = app_on(&path, &daemon);
    app.change(remember_daemon_logs);
    quit(app);

    delete(&daemon, "daemon-logs");
    create_with_the_id_of_daemon_logs(&daemon, "brand-new");

    let app = app_on(&path, &daemon);
    assert!(app.has("workspace-brand-new"));
    assert!(local(&app).is_empty());
    assert!(leads_the_sidebar(&app, fixtures::FIRST_WORKSPACE));
}

#[test]
fn a_delete_that_fails_costs_nothing() {
    // The daemon hides a workspace while deleting it and lists it again when
    // the delete fails.
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = Harness::builder().daemon(daemon.clone()).start();
    app.change(remember_daemon_logs);
    let hidden = fixtures::inventory();

    delete(&daemon, "daemon-logs");
    app.emit(workspaces_changed());
    assert!(!app.has("workspace-daemon-logs"));
    assert_daemon_logs_remembered(&app);

    daemon.set_inventory(hidden);
    app.emit(workspaces_changed());
    assert_daemon_logs_remembered(&app);
    assert!(leads_the_sidebar(&app, "daemon-logs"));
}

#[test]
fn another_daemon_behind_the_same_connection_starts_clean() {
    let path = scratch("replaced");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_self_id(Some("first"));
    let mut app = app_on(&path, &daemon);
    app.change(remember_daemon_logs);
    quit(app);

    let app = app_on(&path, &daemon);
    assert_daemon_logs_remembered(&app);
    quit(app);

    // The connection now reaches a daemon with other data. Its workspace 3
    // is not the one that was pinned, whatever it is called.
    daemon.set_self_id(Some("second"));
    let app = app_on(&path, &daemon);
    assert!(local(&app).is_empty());
    assert!(leads_the_sidebar(&app, fixtures::FIRST_WORKSPACE));
}

#[test]
fn another_daemon_behind_the_same_connection_does_not_reopen_the_old_panes() {
    let path = scratch("replaced-panes");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_self_id(Some("first"));
    let logs = Route::Workspace {
        name: "daemon-logs".to_owned(),
    };
    let mut app = app_on(&path, &daemon);
    app.dispatch(Msg::Navigate(logs.clone()));
    quit(app);

    let app = app_on(&path, &daemon);
    assert_eq!(
        *app.state().nav.current(),
        logs,
        "the same daemon: back where it was"
    );
    quit(app);

    // The workspaces answer before the daemon says which daemon it is, and
    // this one has the same ids in the same folders. The pane put back on
    // the strength of that is closed again once it has named itself.
    daemon.set_self_id(Some("second"));
    let app = app_on(&path, &daemon);
    assert_eq!(*app.state().nav.current(), Route::default());
    assert_eq!(local(&app).panes.workspaces, Vec::<WorkspaceId>::new());
    quit(app);

    // The same, when the workspace is renamed between the pane coming back
    // and the daemon naming itself: it is the same workspace by another
    // name, and still not somewhere the person went.
    let mut app = app_on(&path, &daemon);
    app.dispatch(Msg::Navigate(logs.clone()));
    quit(app);
    let mut app = app_on(&path, &daemon);
    assert_eq!(*app.state().nav.current(), logs);
    // As it stands while the repositories have yet to answer.
    app.change(|state| state.screens.workspace.reopened = Some(DAEMON_LOGS));
    rename(&daemon, "daemon-logs", "daemon-journal");
    daemon.set_self_id(Some("third"));
    app.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: "daemon-logs".to_owned(),
        new_name: "daemon-journal".to_owned(),
    });
    assert_eq!(*app.state().nav.current(), Route::default());
}

#[test]
fn a_daemon_replaced_long_after_the_panes_came_back_leaves_the_person_where_they_are() {
    let path = scratch("replaced-later");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_self_id(Some("first"));
    let logs = Route::Workspace {
        name: "daemon-logs".to_owned(),
    };
    let mut app = app_on(&path, &daemon);
    app.dispatch(Msg::Navigate(logs.clone()));
    quit(app);
    // Reopened, and the daemon has since said it is the one remembered.
    let mut app = app_on(&path, &daemon);
    assert_eq!(app.state().screens.workspace.reopened, None);

    daemon.set_self_id(Some("second"));
    app.dispatch(Msg::Refresh);
    assert_eq!(*app.state().nav.current(), logs, "they are looking at it");
    assert!(local(&app).pinned_workspaces.is_empty());
}

#[test]
fn a_failed_read_forgets_nothing() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = Harness::builder().daemon(daemon.clone()).start();
    app.change(remember_daemon_logs);

    daemon.set_unreachable(Some("the service stopped"));
    app.emit(workspaces_changed());
    assert_daemon_logs_remembered(&app);
}

#[test]
fn pinning_a_workspace_nobody_has_heard_of_does_nothing() {
    let mut app = Harness::new();
    app.dispatch(Msg::TogglePin("no-such-workspace".into()));
    assert!(local(&app).is_empty());
}

#[test]
fn a_damaged_settings_file_is_kept_and_the_person_is_told() {
    let path = scratch("damaged");
    std::fs::write(&path, "{ this is not json").unwrap();
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());

    let mut app = app_on(&path, &daemon);
    let notice = app.state().shell.notice.clone().unwrap();
    assert!(notice.contains("damaged-"), "{notice}");
    assert!(app.has("sidebar-notice"));
    app.assert_accessible();
    assert!(app.snapshot("settings-file-damaged-dark").exists());

    // The app works, and saving does not clear what the person was told.
    app.dispatch(Msg::TogglePin("daemon-logs".into()));
    app.change(flush_prefs);
    assert_eq!(app.state().shell.notice.as_deref(), Some(notice.as_str()));
    assert!(
        path.exists(),
        "a fresh file was written beside the kept one"
    );

    std::fs::write(&path, "{ this is not json").unwrap();
    let mut light = Harness::builder()
        .light()
        .prefs(PrefsStore::file_without_timer(path))
        .start();
    assert!(light.snapshot("settings-file-damaged-light").exists());
}

#[test]
fn settings_from_a_newer_version_are_left_alone_and_the_person_is_told() {
    let path = scratch("newer");
    let newer = r#"{"version":999,"something_new":true}"#;
    std::fs::write(&path, newer).unwrap();
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());

    let mut app = app_on(&path, &daemon);
    assert_eq!(
        app.state().shell.notice.as_deref(),
        Some(strings::prefs::NEWER_VERSION)
    );
    app.dispatch(Msg::TogglePin("daemon-logs".into()));
    assert!(
        leads_the_sidebar(&app, "daemon-logs"),
        "the app still works"
    );
    assert!(app.snapshot("settings-file-newer-dark").exists());
    quit(app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn a_save_that_fails_is_shown_and_cleared_when_saving_works_again() {
    let path = scratch("save-fails");
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let mut app = app_on(&path, &daemon);

    // A folder in the file's place makes the write fail.
    std::fs::create_dir_all(&path).unwrap();
    app.dispatch(Msg::TogglePin("daemon-logs".into()));
    app.change(flush_prefs);
    let notice = app.state().shell.notice.clone().unwrap();
    assert!(
        notice.starts_with("Your settings could not be saved"),
        "{notice}"
    );
    assert!(
        leads_the_sidebar(&app, "daemon-logs"),
        "the change still applies"
    );

    std::fs::remove_dir(&path).unwrap();
    app.change(flush_prefs);
    assert_eq!(app.state().shell.notice, None);
}
