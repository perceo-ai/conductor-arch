//! What the menu on several selected rows does.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::Mods;

use crate::shell::sidebar::tests::{agreeable, changes, rows_of};
use crate::strings::sidebar_arrange as copy;
use crate::testing::Harness;

fn two_selected() -> Harness {
    let mut app = Harness::builder().daemon(agreeable()).start();
    app.click_with("workspace-daemon-logs", Mods::CMD);
    app.click_with("workspace-checkout-copy", Mods::CMD);
    app
}

fn choose(app: &mut Harness, item: &str) {
    app.secondary_click("workspace-daemon-logs");
    app.click(&format!("context-menu-{item}"));
}

fn archive(workspace: &str) -> ArchcarRequest {
    ArchcarRequest::ArchiveWorkspace {
        workspace: workspace.to_owned(),
        remove_worktree: false,
    }
}

#[test]
fn archives_each_at_once_and_one_undo_brings_all_back() {
    let mut app = two_selected();
    assert!(app.has_text(&copy::selected(2)));
    choose(&mut app, "archive");
    assert_eq!(
        changes(&app),
        [archive("daemon-logs"), archive("checkout-copy")]
    );
    assert!(app.has_text(&copy::archived(2)));
    assert!(!app.has("selection-bar"));
    let undo = app
        .tree()
        .walk()
        .find(|node| node.role == "button" && node.name.as_deref() == Some(copy::UNDO))
        .and_then(|node| node.key.clone())
        .expect("the toast's undo button");
    app.click(&undo);
    let restored = changes(&app)
        .into_iter()
        .filter(|request| matches!(request, ArchcarRequest::RestoreWorkspace { .. }))
        .count();
    assert_eq!(restored, 2);
}

#[test]
fn one_refusal_does_not_stop_the_rest_and_is_named() {
    let mut app = two_selected();
    app.daemon.respond(|request| {
        (*request == archive("daemon-logs")).then(|| ArchcarResponse::Error {
            message: "a merge is running".to_owned(),
        })
    });
    choose(&mut app, "archive");
    assert!(changes(&app).contains(&archive("checkout-copy")));
    assert!(app.has_text(&copy::archive_failed(1, 2)));
    assert!(app.has_text(&copy::archived(1)));
}

#[test]
fn deleting_names_every_workspace_and_asks_once() {
    let mut app = two_selected();
    choose(&mut app, "delete");
    assert_eq!(changes(&app), []);
    assert!(app.has_text(&copy::delete_title(2)));
    let names = ["daemon-logs".to_owned(), "checkout-copy".to_owned()];
    assert!(app.has_text(&copy::delete_detail(&names)));
    app.click("prompt-confirm");
    assert_eq!(changes(&app).len(), 2);
}

#[test]
fn pins_all_of_them_and_files_them_together() {
    let mut app = two_selected();
    choose(&mut app, "pin");
    assert_eq!(rows_of(&app, "conductor")[0], "workspace-daemon-logs");
    assert_eq!(rows_of(&app, "storefront")[0], "workspace-checkout-copy");
}

#[test]
fn a_row_outside_the_selection_keeps_its_own_menu() {
    let mut app = two_selected();
    app.secondary_click("workspace-sidebar-polish");
    assert!(app.has("context-menu-rename"));
    assert!(!app.has_text(copy::ARCHIVE_ALL));
}
