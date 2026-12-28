//! The Files panel through the real window: the tree, its keyboard, its
//! context menu and its three quiet states.

mod parity;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{Key, Mods};

use super::super::file_tab;
use super::super::file_tests::{RETRY, WORKSPACE, open, row, start, start_with};
use super::TREE_KEY;
use crate::strings::files as copy;
use crate::testing::{Harness, Node};

fn press(app: &mut Harness, key: Key) {
    app.press(key, Mods::default());
}

fn item<'a>(tree: &'a Node, path: &str) -> &'a Node {
    tree.find(&row(path))
        .unwrap_or_else(|| panic!("{path} is not in the tree"))
}

fn is_open(app: &Harness, folder: &str) -> bool {
    app.state()
        .screens
        .workspace
        .files
        .listing(WORKSPACE)
        .tree
        .is_expanded(folder)
}

/// Press Down until the tree's cursor is on `path`.
fn walk_to(app: &mut Harness, path: &str) {
    for _ in 0..listing_len(app) {
        let files = &app.state().screens.workspace.files;
        if files.listing(WORKSPACE).tree.cursor() == Some(path) {
            return;
        }
        press(app, Key::Down);
    }
    panic!("the cursor never reached {path}");
}

fn listing_len(app: &Harness) -> usize {
    let files = &app.state().screens.workspace.files;
    files.listing(WORKSPACE).tree.visible_len() + 1
}

#[test]
fn folders_start_closed_with_folders_before_files() {
    let (mut app, _) = start();
    assert!(app.has(&row("src")));
    assert!(!app.has(&row(RETRY)), "a closed folder shows nothing inside");

    let tree = app.dump_tree("files-collapsed");
    let panel = tree.find(TREE_KEY).expect("the tree is on screen");
    assert_eq!(panel.role, "tree");
    assert_eq!(panel.name.as_deref(), Some(copy::PANEL));
    let rows: Vec<&str> = panel
        .walk()
        .filter(|node| node.role == "tree-item")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(
        rows,
        ["assets", "data", "docs", "notes", "src", ".gitignore", "Cargo.toml", "README.md"]
    );
    let folder = item(&tree, "src");
    assert_eq!(folder.level, Some(1));
    assert!(folder.has_state("collapsed"));
    assert!(folder.can("expand"));

    app.assert_accessible();
    app.snapshot("files-collapsed-dark");
    start_with(true).0.snapshot("files-collapsed-light");
}

#[test]
fn an_open_folder_shows_its_files_one_level_down() {
    let (mut app, _) = start();
    app.click(&row("src"));
    app.click(&row("src/ui"));

    let tree = app.dump_tree("files-expanded");
    assert!(item(&tree, "src").has_state("expanded"));
    assert_eq!(item(&tree, "src/ui").level, Some(2));
    assert_eq!(item(&tree, "src/ui/button.tsx").level, Some(3));
    assert_eq!(item(&tree, RETRY).level, Some(2));

    app.assert_accessible();
    app.snapshot("files-expanded-dark");
}

#[test]
fn arrow_keys_open_and_close_a_folder() {
    let (mut app, _) = start();
    app.focus_by_role("tree", copy::PANEL);
    walk_to(&mut app, "src");
    press(&mut app, Key::Right);
    assert!(is_open(&app, "src"));
    assert!(app.has(&row(RETRY)));

    press(&mut app, Key::Left);
    assert!(!is_open(&app, "src"));
    assert!(!app.has(&row(RETRY)));
}

#[test]
fn choosing_a_file_opens_it_and_moves_the_keyboard_to_it() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    assert!(app.has("file-tab"));
    assert!(app.has_text(RETRY));
    assert_eq!(app.focused().as_deref(), Some(file_tab::FOCUS_KEY));
    assert!(item(&app.tree(), RETRY).has_state("selected"));
}

#[test]
fn enter_opens_the_file_under_the_cursor() {
    let (mut app, _) = start();
    app.click(&row("src"));
    app.focus_by_role("tree", copy::PANEL);
    walk_to(&mut app, RETRY);
    press(&mut app, Key::Enter);
    let tab = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    assert_eq!(tab.open.as_ref().map(|file| file.path.as_str()), Some(RETRY));
}

#[test]
fn a_row_menu_offers_the_ways_out_of_the_app() {
    let (mut app, _) = start();
    app.click(&row("src"));
    app.secondary_click(&row(RETRY));
    assert!(app.has("context-menu-default-app"), "have {:?}", app.keys());
    assert!(app.has("context-menu-reveal"));
    app.assert_accessible();
    app.snapshot("files-menu-dark");
    press(&mut app, Key::Escape);
    assert!(!app.has("context-menu-default-app"));

    // A folder opens in the file manager; it has no default app.
    app.secondary_click(&row("docs"));
    assert!(app.has("context-menu-file-manager"));
    assert!(!app.has("context-menu-default-app"));
}

#[test]
fn a_fresh_list_keeps_folders_open_and_drops_what_is_gone() {
    let (mut app, _) = start();
    app.click(&row("src"));
    app.daemon.respond(|request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: vec!["src/lib.rs".to_owned(), "src/new.rs".to_owned()],
        }),
        _ => None,
    });
    app.dispatch(crate::update::Msg::Resync);
    assert!(is_open(&app, "src"));
    assert!(app.has(&row("src/new.rs")));
    assert!(!app.has(&row(RETRY)));
    assert!(!app.has(&row("docs")));
}

#[test]
fn a_list_that_cannot_be_read_says_so_and_can_be_tried_again() {
    let (mut app, _) = start();
    let failing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let fail = failing.clone();
    app.daemon.respond(move |request| match request {
        ArchcarRequest::ListWorkspaceFiles { .. }
            if fail.load(std::sync::atomic::Ordering::SeqCst) =>
        {
            Some(ArchcarResponse::Error {
                message: "workspace directory is missing".to_owned(),
            })
        }
        _ => None,
    });
    app.change(|app| super::update(app, super::Msg::Retry(WORKSPACE.to_owned())));
    assert!(app.has("files-failed"));
    assert!(app.has_text(copy::NOT_LISTED));
    app.assert_accessible();
    app.snapshot("files-failed-dark");

    failing.store(false, std::sync::atomic::Ordering::SeqCst);
    app.click("files-retry");
    assert!(app.has(&row("src")));
}

#[test]
fn a_workspace_with_no_files_says_so() {
    let (mut app, _) = start();
    app.daemon.respond(|request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: Vec::new(),
        }),
        _ => None,
    });
    app.dispatch(crate::update::Msg::Resync);
    assert!(app.has("files-empty"));
    assert!(app.has_text(copy::NO_FILES));
}

#[test]
fn a_list_the_daemon_cut_says_so_above_the_tree() {
    let (mut app, _) = start();
    assert!(!app.has("files-cut"), "a whole list says nothing");
    app.daemon.respond(|request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: true,
            files: vec!["README.md".to_owned(), "src/lib.rs".to_owned()],
        }),
        _ => None,
    });
    app.dispatch(crate::update::Msg::Resync);
    assert!(app.has("files-cut"));
    assert!(app.has_text(&copy::first_files(2)));
    assert!(app.has(&row("src")));
    app.assert_accessible();
    app.snapshot("files-cut-dark");
}
