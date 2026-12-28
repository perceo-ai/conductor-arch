//! The Changes panel: scopes, failures and answers that arrive late.

mod names;
mod parity;
mod reviewing;

use archductor_core::archcar::protocol::{ArchcarEvent, WorkspaceChangeScope};

use crate::screens::workspace::tests::review::{RETRY, WORKSPACE, commit_scope, daemon, scope_requests, start};
use crate::state::Route;
use crate::strings::{changes as copy};
use crate::testing::{Harness};

#[test]
fn the_scope_picker_lists_each_scope() {
    let mut app = start(false);
    app.click("changes-scope-trigger");
    app.snapshot("changes-scope-picker");
    assert!(app.has_text(copy::RECENT_COMMITS));
    assert!(app.has_text("c7fec7f Add jitter to retry backoff"));
    app.assert_accessible();

    app.click("changes-scope-option-1");
    let panel = app.state().screens.workspace.changes.panel(WORKSPACE);
    assert_eq!(panel.scope, WorkspaceChangeScope::Uncommitted);
    assert_eq!(scope_requests(&app, &WorkspaceChangeScope::Uncommitted), 1);
    let tree = app.tree();
    assert_eq!(
        tree.find("change-NOTES.md").unwrap().description.as_deref(),
        Some("NOTES.md, 3 added, 0 removed, untracked")
    );
    assert_eq!(
        tree.find(&format!("change-{RETRY}"))
            .unwrap()
            .description
            .as_deref(),
        Some("src/retry.rs, 1 added, 1 removed, partly staged")
    );
    assert!(app.has_text(copy::UNTRACKED) && app.has_text(copy::PARTLY_STAGED));
    assert!(!app.has("changes-open-commit"));
    app.snapshot("changes-uncommitted-dark");

    // Option 4 is the third commit in the recorded log: c7fec7f.
    app.click("changes-scope-trigger");
    app.click("changes-scope-option-4");
    let panel = app.state().screens.workspace.changes.panel(WORKSPACE);
    assert_eq!(panel.scope, commit_scope());
    assert_eq!(panel.files.ready().map(Vec::len), Some(1));
    assert!(app.has("changes-open-commit"));
    app.assert_accessible();
    app.snapshot("changes-commit-dark");
}

#[test]
fn each_scope_renders_in_light() {
    let mut app = start(true);
    for (scope, name) in [
        (WorkspaceChangeScope::Uncommitted, "changes-uncommitted-light"),
        (commit_scope(), "changes-commit-light"),
    ] {
        app.change(|state| {
            super::update(
                state,
                super::Msg::ChooseScope {
                    workspace: WORKSPACE.to_owned(),
                    scope,
                },
            );
        });
        app.snapshot(name);
    }
}

#[test]
fn a_failed_first_read_can_be_retried_and_a_failed_reread_keeps_the_list() {
    let mut app = Harness::builder().daemon(daemon()).start();
    app.daemon
        .set_unreachable(Some("The background service is not running"));
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    let tree = app.tree();
    assert_eq!(tree.find("changes-failed").unwrap().role, "alert");
    assert!(app.has_text(copy::FAILED));
    assert!(app.has_text(crate::strings::connection::NOT_ANSWERING));
    app.assert_accessible();
    app.snapshot("changes-failed-dark");

    app.daemon.set_unreachable(None);
    app.click("changes-retry");
    assert!(app.has(&format!("change-{RETRY}")));

    app.daemon.set_unreachable(Some("gone again"));
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert!(
        app.has(&format!("change-{RETRY}")),
        "a failed re-read keeps the list"
    );
}

#[test]
fn an_answer_for_a_scope_the_person_left_is_dropped() {
    let mut app = start(false);
    app.change(|state| {
        super::update(
            state,
            super::Msg::FilesLoaded {
                workspace: WORKSPACE.to_owned(),
                scope: WorkspaceChangeScope::Uncommitted,
                result: Ok(Vec::new()),
            },
        );
    });
    assert_eq!(
        app.state().screens.workspace.changes.listed_count(WORKSPACE),
        Some(5)
    );
}

/// A new workspace opens before its files are there: that is no failure.
#[test]
fn a_workspace_that_is_being_made_does_not_say_its_changes_failed() {
    use archductor_core::workspace_start::WorkspacePreparing;
    for (step, failed) in [(Some(WorkspacePreparing::Creating), false), (None, true)] {
        let daemon = daemon();
        let mut inventory = crate::testing::fixtures::inventory();
        for facts in &mut inventory.workspaces {
            facts.preparing.clone_from(&step);
        }
        daemon.set_inventory(inventory);
        let mut app = Harness::builder().daemon(daemon).start();
        app.daemon
            .set_unreachable(Some("The background service is not running"));
        app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
            name: WORKSPACE.to_owned(),
        }));
        assert_eq!(app.has("changes-failed"), failed);
        assert_eq!(app.has("changes-loading"), !failed);
    }
}
