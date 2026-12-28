//! What the Electron Files panel did that no other test here drives
//! (`docs/rune/parity/04-panels.md`, section 1): closing a folder, the order
//! of names, a list past the old cap, what a chosen file asks the daemon
//! for, and each entry of a row's menu.

use std::path::{Path, PathBuf};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use rune::{Key, Mods};

use super::{is_open, walk_to};
use crate::os::host::HostCall;
use crate::screens::workspace::file_tests::{
    RETRY, WORKSPACE, asked, daemon, open, row, start,
};
use crate::screens::workspace::files::{self, TREE_KEY};
use crate::screens::workspace::workbench::model::PanelId;
use crate::screens::workspace::{Fetch, workbench};
use crate::state::Route;
use crate::strings::files as copy;
use crate::testing::Harness;

/// Where the fixture keeps the first workspace's files.
const FOLDER: &str = "/workspaces/conductor/payments-retry";

/// Files shares a tab group with Changes: bring it to the front.
fn show_files(app: &mut Harness) {
    if !app.has("files-panel") {
        app.click("tab-files");
    }
}

fn started() -> Harness {
    let (mut app, _) = start();
    show_files(&mut app);
    app
}

/// Make the daemon list `paths` from now on, and have the panel read them.
fn list(app: &mut Harness, paths: Vec<String>) {
    app.daemon.respond(move |request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: paths.clone(),
        }),
        _ => None,
    });
    app.dispatch(crate::update::Msg::Resync);
}

/// The names of the rows on show, top to bottom.
fn row_names(app: &Harness) -> Vec<String> {
    let tree = app.tree();
    let panel = tree.find(TREE_KEY).expect("the tree is on screen");
    panel
        .walk()
        .filter(|node| node.role == "tree-item")
        .filter_map(|node| node.name.clone())
        .collect()
}

/// Put a path on the scripted computer, so opening it has something to open.
fn on_disk(app: &mut Harness, relative: &str) -> PathBuf {
    let path = Path::new(FOLDER).join(relative);
    let made = path.clone();
    app.change(move |state| {
        state.os.host.create(Path::new(FOLDER));
        state.os.host.create(&made);
    });
    path
}

#[test]
fn pressing_an_open_folder_closes_it_again() {
    let mut app = started();
    app.click(&row("src"));
    assert!(is_open(&app, "src"));
    assert!(app.has(&row(RETRY)));

    app.click(&row("src"));
    assert!(!is_open(&app, "src"));
    assert!(!app.has(&row(RETRY)), "a closed folder draws nothing inside");
}

#[test]
fn folders_come_first_and_numbers_in_names_sort_by_value() {
    let mut app = started();
    let paths = ["file10.txt", "file2.txt", "zeta/a.txt", "alpha.txt", "beta/b.txt"];
    list(&mut app, paths.map(str::to_owned).to_vec());
    assert_eq!(
        row_names(&app),
        ["beta", "zeta", "alpha.txt", "file2.txt", "file10.txt"]
    );
}

#[test]
fn a_list_longer_than_the_old_cap_is_shown_whole() {
    let mut app = started();
    // Electron cut the tree at 400 paths; here the daemon's answer is the list.
    let paths: Vec<String> = (0..450).map(|n| format!("gen/file-{n:03}.rs")).collect();
    list(&mut app, paths);
    app.click(&row("gen"));
    let listing = app.state().screens.workspace.files.listing(WORKSPACE);
    assert!(listing.tree.contains("gen/file-449.rs"));
    assert_eq!(listing.tree.visible_len(), 451, "the folder and every file in it");
}

#[test]
fn the_panel_says_it_is_loading_until_the_list_arrives() {
    let mut app = started();
    app.change(|state| {
        state.screens.workspace.files.listing_mut(WORKSPACE).load = Fetch::Loading;
    });
    let tree = app.tree();
    let status = tree.find("files-loading").expect("the loading line");
    assert_eq!(status.role, "status");
    assert!(app.has_text(copy::LOADING));
    assert!(!app.has(TREE_KEY));

    app.change(|state| {
        files::update(
            state,
            files::Msg::Listed {
                workspace: WORKSPACE.to_owned(),
                result: Ok(files::Files {
                    paths: vec!["only.rs".to_owned()],
                    truncated: false,
                }),
            },
        );
    });
    assert!(!app.has("files-loading"));
    assert_eq!(row_names(&app), ["only.rs"]);
}

#[test]
fn choosing_a_file_asks_for_its_diff_against_every_change() {
    let mut app = started();
    open(&mut app, RETRY);
    let diffs = asked(&app, |request| {
        matches!(
            request,
            ArchcarRequest::GetWorkspaceDiff { workspace, path, scope, .. }
                if workspace == WORKSPACE
                    && path.as_deref() == Some(RETRY)
                    && *scope == WorkspaceChangeScope::All
        )
    });
    assert_eq!(diffs, 1);
}

#[test]
fn choosing_a_file_brings_back_a_chat_panel_that_was_folded_away() {
    let mut app = started();
    let chat_group = workbench::active(app.state())
        .layout
        .leaf_of(PanelId::Chat)
        .map(|leaf| leaf.id.clone())
        .expect("the layout has a chat group");
    app.change(|state| {
        workbench::update(
            state,
            workbench::Msg::Collapse {
                leaf: chat_group,
                collapsed: true,
            },
        );
    });
    assert!(!app.has("chat-strip-1"), "the chat panel is folded away");

    open(&mut app, RETRY);
    assert!(
        app.has("file-tab"),
        "opening a file shows the panel it opens in: {:?}",
        app.keys()
    );
}

#[test]
fn the_menu_key_opens_the_menu_of_the_row_under_the_cursor() {
    let mut app = started();
    app.focus_by_role("tree", copy::PANEL);
    walk_to(&mut app, "docs");
    app.press(Key::ContextMenu, Mods::default());
    assert!(app.has("context-menu-file-manager"), "have {:?}", app.keys());
}

#[test]
fn a_file_row_menu_opens_the_file_in_cursor_or_vs_code() {
    let mut app = started();
    let file = on_disk(&mut app, RETRY);
    app.change(|state| {
        state.os.host.install("cursor");
        state.os.host.install("code");
    });
    app.click(&row("src"));
    for (entry, program) in [("context-menu-cursor", "cursor"), ("context-menu-code", "code")] {
        app.secondary_click(&row(RETRY));
        assert!(app.has(entry), "have {:?}", app.keys());
        app.click(entry);
        assert!(!app.has(entry), "choosing an entry closes the menu");
        let Some(HostCall::Launch(launched)) = app.state().os.host.calls().pop() else {
            panic!("nothing was launched for {entry}");
        };
        assert_eq!(launched.program, program);
        assert_eq!(launched.arguments, [file.to_string_lossy().into_owned()]);
    }
    assert_eq!(app.state().shell.notice, None);
}

#[test]
fn a_row_menu_opens_a_file_in_its_default_app_and_a_folder_in_the_file_manager() {
    let mut app = started();
    let file = on_disk(&mut app, RETRY);
    let folder = on_disk(&mut app, "docs");
    app.click(&row("src"));

    app.secondary_click(&row(RETRY));
    app.click("context-menu-default-app");
    assert_eq!(
        app.state().os.host.calls().pop(),
        Some(HostCall::OpenPath(file))
    );

    app.secondary_click(&row("docs"));
    app.click("context-menu-file-manager");
    assert_eq!(
        app.state().os.host.calls().pop(),
        Some(HostCall::OpenPath(folder))
    );
    assert_eq!(app.state().shell.notice, None);
}

#[test]
fn a_row_has_no_menu_while_the_workspace_has_no_folder() {
    let (daemon, _) = daemon();
    daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == WORKSPACE {
                workspace.path = String::new();
            }
        }
    });
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace {
            name: WORKSPACE.to_owned(),
        })
        .start();
    show_files(&mut app);
    app.secondary_click(&row("docs"));
    assert!(!app.has("context-menu-file-manager"), "have {:?}", app.keys());
}
