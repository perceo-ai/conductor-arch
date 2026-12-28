//! The sidebar's doors into other parts of the app: each control opens the
//! real thing, and what a menu offers follows where the workspace lives.

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Mods};

use crate::daemon::DaemonId;
use crate::daemon::machines::Machine;
use crate::screens::dialogs::{self, Dialog};
use crate::screens::settings::machines::{ADD_DIALOG, FLOW_DIALOG};
use crate::shell::sidebar::tests::{agreeable, changes};
use crate::strings::sidebar_menus as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

fn studio() -> Machine {
    Machine {
        id: "studio".into(),
        label: "Studio".into(),
        address: "studio.example:7420".into(),
        parsed: None,
    }
}

/// Choose `item` from the menu on the row keyed `row`.
fn choose(harness: &mut Harness, row: &str, item: &str) {
    harness.secondary_click(row);
    harness.click(&format!("context-menu-{item}"));
}

#[test]
fn the_archductor_doors_open_its_dialogs() {
    // The keys the Archductor screen draws its two dialogs under.
    const CREATE: &str = "archductor-create";
    const WATCH: &str = "archductor-watch";
    let mut app = Harness::new();
    app.click("new-archductor");
    assert!(app.state().overlays.is_open(CREATE));
    app.press(Key::Escape, Mods::NONE);
    assert!(!app.state().overlays.is_open(CREATE));
    choose(&mut app, "archductor-1", "targets");
    assert!(app.state().overlays.is_open(WATCH));
}

#[test]
fn more_actions_opens_the_workspace_actions_dialog_for_that_row() {
    let mut app = Harness::new();
    choose(&mut app, "workspace-daemon-logs", "more");
    assert_eq!(
        dialogs::on_show(app.state()),
        Some(Dialog::WorkspaceActions {
            workspace: "daemon-logs".into()
        })
    );
    app.assert_accessible();
}

#[test]
fn duplicating_from_the_sidebar_still_returns_focus_to_the_row() {
    let mut app = Harness::new();
    choose(&mut app, "workspace-daemon-logs", "duplicate");
    assert!(app.has("prompt-input"));
    app.press(Key::Escape, Mods::NONE);
    assert_eq!(app.focused().as_deref(), Some("workspace-daemon-logs"));
}

#[test]
fn the_machine_switcher_opens_the_add_machine_dialog() {
    let mut app = Harness::new();
    app.click("machine-switcher-trigger");
    app.click("machine-switcher-add");
    assert!(app.state().overlays.is_open(ADD_DIALOG));
    app.assert_accessible();
}

#[test]
fn a_workspace_on_this_computer_is_not_offered_a_copy_to_it() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_machines(vec![studio()]);
    let mut app = Harness::builder().daemon(daemon).start();
    app.secondary_click("workspace-daemon-logs");
    assert!(!app.has("context-menu-copy-here"));
    assert!(app.has("context-menu-transfer-studio"));
    assert!(app.has_text(copy::TRANSFER));
}

#[test]
fn a_workspace_on_another_machine_can_be_copied_here_but_not_opened_here() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_machines(vec![studio()]);
    daemon.set_identity(DaemonId::Saved("studio".into()));
    let mut app = Harness::builder().daemon(daemon).start();
    app.secondary_click("workspace-daemon-logs");
    let tree = app.tree();
    // Its folder is on the other machine, so the file manager is listed
    // but cannot be chosen.
    let open_in = tree
        .find("context-menu-open-in-0")
        .expect("the file manager");
    assert!(open_in.has_state("disabled"), "{open_in:?}");
    // The machine it is on is not a place to move it to.
    assert!(tree.find("context-menu-transfer-studio").is_none());
    assert!(tree.find("context-menu-copy-here").is_some());

    app.click("context-menu-copy-here");
    // A copy loses nothing, so it starts without asking: its progress is on
    // show, or it has already ended and said so.
    assert!(!app.has("prompt-confirm"));
    let state = app.state();
    assert!(state.overlays.is_open(FLOW_DIALOG) || !state.overlays.toasts.is_empty());
}

#[test]
fn duplicating_asks_for_a_name_and_starts_from_a_copy_name() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    choose(&mut app, "workspace-daemon-logs", "duplicate");
    assert!(app.has("prompt-input"));
    assert!(
        changes(&app).is_empty(),
        "nothing is sent before the answer"
    );
    app.click("prompt-confirm");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::DuplicateWorkspace {
            workspace: "daemon-logs".into(),
            new_name: copy::copy_name("daemon-logs"),
            branch: None,
        }]
    );
}

#[test]
fn an_archive_can_be_undone_from_its_toast() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    choose(&mut app, "workspace-daemon-logs", "archive");
    assert!(!app.has("prompt-confirm"));
    let tree = app.tree();
    let undo = tree
        .walk()
        .find(|node| {
            node.role == "button"
                && node.name.as_deref() == Some(crate::strings::workspaces::UNDO)
                && node
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("toast-"))
        })
        .and_then(|node| node.key.clone())
        .expect("the toast's undo button");
    app.click(&undo);
    assert_eq!(
        changes(&app).last(),
        Some(&ArchcarRequest::RestoreWorkspace {
            workspace: "daemon-logs".into()
        })
    );
}

#[test]
fn an_archductor_is_renamed_and_deleted_only_after_an_answer() {
    let mut app = Harness::builder().daemon(agreeable()).start();
    choose(&mut app, "archductor-1", "rename");
    assert!(app.has("prompt-input"));
    app.press(Key::Text("Ship watch".into()), Mods::NONE);
    app.click("prompt-confirm");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::RenameArchductor {
            id: 1,
            name: "Ship watch".into(),
        }]
    );

    choose(&mut app, "archductor-2", "delete");
    assert!(app.has_text(copy::DELETE_ARCHDUCTOR_DETAIL));
    assert_eq!(changes(&app).len(), 1, "nothing is sent before the answer");
    app.click("prompt-cancel");
    assert_eq!(changes(&app).len(), 1, "and nothing after a no");
    choose(&mut app, "archductor-2", "delete");
    app.click("prompt-confirm");
    assert_eq!(
        changes(&app).last(),
        Some(&ArchcarRequest::DeleteArchductor { id: 2 })
    );
}
