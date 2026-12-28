//! What the menus on sidebar rows do.

use std::path::PathBuf;

use rune::{Key, Mods};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use crate::daemon::DaemonId;
use crate::domain::WorkspaceId;
use crate::screens::dialogs::{self, Dialog};
use crate::settings::PrefsStore;
use crate::settings::SplitDirection;
use crate::shell::sidebar::tests::{agreeable, changes, rows_of};
use crate::state::Route;
use crate::strings::{sidebar_menus as copy, workspaces};
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::flush_prefs;

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "archductor-rune-sidebar-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("prefs.json")
}

fn app_on(path: &std::path::Path, daemon: &FakeDaemon) -> Harness {
    Harness::builder()
        .daemon(daemon.clone())
        .prefs(PrefsStore::file_without_timer(path.to_owned()))
        .start()
}

/// Choose `item` from the menu on the row keyed `row`.
fn choose(harness: &mut Harness, row: &str, item: &str) {
    harness.secondary_click(row);
    harness.click(&format!("context-menu-{item}"));
}

fn rename_in_the_daemon(daemon: &FakeDaemon, from: &str, to: &str) {
    daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == from {
                to.clone_into(&mut workspace.name);
            }
        }
    });
}

#[test]
fn pinning_moves_a_row_to_the_top_and_survives_a_restart() {
    let path = scratch("pin");
    let daemon = agreeable();
    let mut app = app_on(&path, &daemon);
    assert_eq!(rows_of(&app, "conductor")[0], "workspace-payments-retry");
    choose(&mut app, "workspace-daemon-logs", "pin");
    assert_eq!(rows_of(&app, "conductor")[0], "workspace-daemon-logs");
    let row = app.tree().find("workspace-daemon-logs").cloned().unwrap();
    assert!(
        row.description.as_deref().unwrap().contains("Pinned"),
        "the pin is said in words too: {row:?}"
    );
    app.change(flush_prefs);
    drop(app);

    let mut again = app_on(&path, &daemon);
    assert_eq!(rows_of(&again, "conductor")[0], "workspace-daemon-logs");
    // The same item now takes the pin off.
    again.secondary_click("workspace-daemon-logs");
    let item = again.tree().find("context-menu-pin").cloned().unwrap();
    assert_eq!(item.name.as_deref(), Some(copy::UNPIN));
    again.click("context-menu-pin");
    assert_eq!(rows_of(&again, "conductor")[0], "workspace-payments-retry");
}

#[test]
fn renaming_updates_the_row_and_keeps_its_pin() {
    let daemon = agreeable();
    let mut app = Harness::builder().daemon(daemon.clone()).start();
    choose(&mut app, "workspace-daemon-logs", "pin");
    choose(&mut app, "workspace-daemon-logs", "rename");
    assert!(app.has("prompt-input"), "renaming asks for the new name");
    assert!(
        changes(&app).is_empty(),
        "nothing is sent before the answer"
    );
    // The current name starts selected, so typing replaces it.
    app.press(Key::Text("daemon-journal".into()), Mods::default());
    rename_in_the_daemon(&daemon, "daemon-logs", "daemon-journal");
    app.click("prompt-confirm");

    assert_eq!(
        changes(&app),
        [ArchcarRequest::RenameWorkspace {
            workspace: "daemon-logs".into(),
            new_name: "daemon-journal".into(),
        }]
    );
    assert!(!app.has("workspace-daemon-logs"));
    assert_eq!(rows_of(&app, "conductor")[0], "workspace-daemon-journal");
    assert!(
        app.state()
            .prefs
            .view(&DaemonId::Local)
            .pinned_workspaces
            .contains(&WorkspaceId(3))
    );
}

fn set_status(daemon: &FakeDaemon, name: &str, status: &str) {
    daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == name {
                workspace.status = status.into();
            }
        }
    });
}

fn archive_request(name: &str) -> ArchcarRequest {
    ArchcarRequest::ArchiveWorkspace {
        workspace: name.into(),
        remove_worktree: false,
    }
}

#[test]
fn archiving_happens_at_once_and_can_be_undone() {
    let daemon = agreeable();
    let mut app = Harness::builder().daemon(daemon.clone()).start();
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: "daemon-logs".into(),
    }));
    choose(&mut app, "workspace-daemon-logs", "archive");
    assert!(!app.has("prompt-confirm"), "nothing would be lost");
    assert_eq!(changes(&app).last(), Some(&archive_request("daemon-logs")));
    // The daemon still lists it as open here: the row does not wait.
    assert!(!app.has("workspace-daemon-logs"));
    let archived = workspaces::archived("Daemon Logs");
    let said = app.state().overlays.toasts.messages().join("|");
    assert!(said.contains(&archived), "{said}");
    app.snapshot("sidebar-archived-undo-dark");

    set_status(&daemon, "daemon-logs", "archived");
    app.dispatch(crate::update::Msg::Refresh);
    set_status(&daemon, "daemon-logs", "active");
    app.click_role("button", workspaces::UNDO);
    // Opening it again reads it again, so the restore is not the last request.
    let restore = ArchcarRequest::RestoreWorkspace {
        workspace: "daemon-logs".into(),
    };
    assert!(changes(&app).contains(&restore));
    assert!(app.has("workspace-daemon-logs"));
    assert_eq!(app.state().nav.workspace(), Some("daemon-logs"));
}

#[test]
fn archiving_asks_first_when_an_agent_would_be_stopped() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    for event in fixtures::agents_at_work(fixtures::FIRST_WORKSPACE, 1) {
        app.emit(event);
    }
    // One at work, and one that waits for an answer.
    for name in [fixtures::FIRST_WORKSPACE, fixtures::SECOND_WORKSPACE] {
        choose(&mut app, &format!("workspace-{name}"), "archive");
        assert!(app.has_text(workspaces::ARCHIVE_DETAIL), "{name}");
        assert_eq!(app.focused().as_deref(), Some("prompt-cancel"));
        app.click("prompt-cancel");
        assert!(changes(&app).is_empty(), "nothing after a no");
        assert!(app.has(&format!("workspace-{name}")));
    }
    choose(&mut app, "workspace-payments-retry", "archive");
    app.click("prompt-confirm");
    assert_eq!(changes(&app), [archive_request("payments-retry")]);
}

#[test]
fn a_refused_archive_puts_the_row_back() {
    let daemon = agreeable();
    daemon.respond(|request| {
        matches!(request, ArchcarRequest::ArchiveWorkspace { .. }).then(|| ArchcarResponse::Error {
            message: "the archive script failed".to_owned(),
        })
    });
    let mut app = Harness::builder().daemon(daemon).start();
    choose(&mut app, "workspace-daemon-logs", "archive");
    app.settle();
    assert!(app.has("workspace-daemon-logs"));
    let said = app.state().overlays.toasts.messages().join("|");
    assert!(said.contains(workspaces::ARCHIVE_FAILED), "{said}");
}

#[test]
fn deleting_says_what_is_lost_and_asks_first() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    choose(&mut app, "workspace-daemon-logs", "delete");
    assert!(app.has_text(&copy::delete_detail("work/daemon-logs")));
    assert!(
        changes(&app).is_empty(),
        "nothing is sent before the answer"
    );
    app.click("prompt-confirm");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::DeleteWorkspace {
            workspace: "daemon-logs".into(),
            remove_worktree: true,
            delete_branch: true,
        }]
    );
}

#[test]
fn a_refusal_is_said_and_changes_nothing() {
    // The plain fake has no answer for a rename: it refuses.
    let mut app = Harness::new();
    choose(&mut app, "workspace-daemon-logs", "rename");
    // The current name starts selected, so typing replaces it.
    app.press(Key::Text("daemon-journal".into()), Mods::default());
    app.click("prompt-confirm");
    assert!(
        app.state()
            .overlays
            .toasts
            .messages()
            .contains(&copy::RENAME_FAILED)
    );
    assert!(app.has("workspace-daemon-logs"));
}

#[test]
fn a_repository_heading_has_a_menu_a_keyboard_can_reach() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.click("repository-conductor-menu-trigger");
    let item = app
        .tree()
        .find("repository-conductor-menu-fold")
        .cloned()
        .unwrap();
    assert_eq!(item.name.as_deref(), Some(copy::COLLAPSE));
    app.click("repository-conductor-menu-fold");
    assert!(!app.has("workspace-daemon-logs"), "the group folded");

    app.click("repository-conductor-menu-trigger");
    app.click("repository-conductor-menu-remove");
    assert!(app.has_text(&copy::remove_repository_title("conductor")));
    assert!(
        changes(&app).is_empty(),
        "nothing is sent before the answer"
    );
    app.click("prompt-confirm");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::RemoveRepository {
            repository: "conductor".into(),
        }]
    );
}

#[test]
fn an_archductor_row_can_pause_its_watch() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    choose(&mut app, "archductor-1", "watch");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::SetArchductorWatchPaused {
            id: 1,
            paused: true,
        }]
    );
    // Night shift is paused already, so its item resumes.
    app.secondary_click("archductor-2");
    let item = app.tree().find("context-menu-watch").cloned().unwrap();
    assert_eq!(item.name.as_deref(), Some(copy::RESUME_WATCH));
}

#[test]
fn the_plus_buttons_open_the_repository_and_workspace_dialogs() {
    let mut app = Harness::new();
    app.click("sidebar-add-repository");
    assert!(app.state().overlays.is_open(Dialog::AddRepository.key()));
    assert!(app.has("add-repository-path"));
    app.press(Key::Escape, Mods::default());
    assert!(!app.state().overlays.is_open(Dialog::AddRepository.key()));

    app.click("repository-storefront-new-workspace");
    let showing = |app: &Harness| dialogs::on_show(app.state());
    let new_workspace = |repository: &str| Dialog::NewWorkspace {
        repository: repository.into(),
    };
    assert_eq!(showing(&app), Some(new_workspace("storefront")));
    assert!(app.state().overlays.is_open(new_workspace("").key()));
    app.press(Key::Escape, Mods::default());
    assert_eq!(showing(&app), None);

    // The repository's own menu offers the same dialog.
    app.click("repository-conductor-menu-trigger");
    app.click("repository-conductor-menu-new-workspace");
    assert_eq!(showing(&app), Some(new_workspace("conductor")));
}

#[test]
fn a_workspace_opens_beside_the_one_showing() {
    let mut app = Harness::builder()
        .route(Route::Workspace {
            name: "payments-retry".into(),
        })
        .start();
    let panes = |app: &Harness| app.state().prefs.view(&DaemonId::Local).panes.clone();
    assert_eq!(panes(&app).workspaces, [WorkspaceId(1)]);

    choose(&mut app, "workspace-daemon-logs", "split-right");
    let layout = panes(&app);
    assert_eq!(layout.workspaces, [WorkspaceId(1), WorkspaceId(3)]);
    assert_eq!(layout.direction, SplitDirection::Right);
    // The new pane has the focus, so the route follows it.
    assert_eq!(app.state().nav.workspace(), Some("daemon-logs"));

    // There is no room for a third pane, so the next one takes the pane
    // without focus and the two stay as they were arranged.
    choose(&mut app, "workspace-fix-flaky-sync", "split-down");
    let layout = panes(&app);
    assert_eq!(layout.workspaces, [WorkspaceId(4), WorkspaceId(3)]);
    assert_eq!(layout.direction, SplitDirection::Right);

    // From one pane, "split down" stacks the two.
    let mut app = Harness::builder()
        .route(Route::Workspace {
            name: "payments-retry".into(),
        })
        .start();
    choose(&mut app, "workspace-daemon-logs", "split-down");
    assert_eq!(panes(&app).direction, SplitDirection::Down);
}
