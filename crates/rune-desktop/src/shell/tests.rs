//! The shortcut list, the hints, confirmations and the menu bar.

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Modifier, Mods};

use crate::commands::{self, COMMANDS, CommandId};
use crate::os::Platform;
use crate::settings::{Keymap as Overrides, PrefsStore};
use crate::state::Route;
use crate::strings::{self, commands as command_copy, shortcuts as copy};
use crate::testing::{Harness, fixtures};
use crate::theme::{size, space};
use crate::update::flush_prefs;

const PRIMARY: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const PRIMARY_SHIFT: Mods = Mods {
    shift: true,
    ..PRIMARY
};

fn on_workspace(name: &str) -> Harness {
    Harness::builder()
        .route(Route::Workspace {
            name: name.to_owned(),
        })
        .start()
}

fn hold_alt(harness: &mut Harness, pressed: bool) {
    let key = Key::Modifier {
        modifier: Modifier::AltLeft,
        pressed,
    };
    let mods = Mods {
        alt: pressed,
        ..Mods::NONE
    };
    harness.press(key, mods);
}

#[test]
fn the_shortcut_list_names_every_command_and_its_keys() {
    let mut harness = Harness::new();
    harness.press(Key::Command('/'), PRIMARY);
    assert!(harness.state().shell.shortcuts.open);
    assert!(harness.snapshot("shortcuts-dark").exists());
    let tree = harness.dump_tree("shortcuts");
    let dialog = tree.find_role("dialog", copy::TITLE).unwrap();
    for command in COMMANDS {
        let line = dialog.find(&format!("shortcut-{}", command.id.id()));
        let name = line.and_then(|line| line.name.clone()).unwrap_or_default();
        assert!(
            name.starts_with(command.label),
            "{:?}: {name:?}",
            command.id
        );
    }
    let unbound = dialog.find("shortcut-go-history").unwrap();
    assert!(unbound.name.as_deref().unwrap().ends_with(copy::UNASSIGNED));
    harness.assert_accessible();
    harness.press(Key::Escape, Mods::NONE);
    assert!(!harness.state().shell.shortcuts.open);

    let mut light = Harness::builder().light().start();
    light.press(Key::Command('/'), PRIMARY);
    assert!(light.snapshot("shortcuts-light").exists());
}

#[test]
fn holding_alt_shows_hints_and_letting_go_hides_them() {
    let mut harness = Harness::new();
    assert!(!harness.has("hint-palette-open"));
    hold_alt(&mut harness, true);
    assert!(harness.snapshot("hints-dark").exists());
    let tree = harness.dump_tree("hints");
    let filter = tree.find("hint-palette-open").unwrap();
    assert!(
        filter
            .name
            .as_deref()
            .unwrap()
            .starts_with(command_copy::OPEN_PALETTE),
        "{filter:?}"
    );
    assert!(tree.find("hint-workspace-switch-1").is_some());
    assert!(tree.find("hint-go-back").is_some());
    harness.assert_accessible();
    hold_alt(&mut harness, false);
    assert!(!harness.has("hint-palette-open"));
}

#[test]
fn holding_alt_on_a_workspace_shows_the_shortcut_of_each_tab_that_has_one() {
    let mut harness = on_workspace("daemon-logs");
    assert!(!harness.has("hint-view-show-changes"));
    hold_alt(&mut harness, true);
    assert!(harness.snapshot("hints-workbench-dark").exists());
    let tree = harness.dump_tree("hints-workbench");
    for (command, name) in [
        (CommandId::ShowChanges, command_copy::SHOW_CHANGES),
        (CommandId::ShowFiles, command_copy::SHOW_FILES),
        (CommandId::ShowChecks, command_copy::SHOW_CHECKS),
        (CommandId::ShowSummary, command_copy::SHOW_SUMMARY),
        (CommandId::ToggleTerminal, command_copy::TOGGLE_TERMINAL),
    ] {
        let key = format!("hint-{}", command.id());
        let hint = tree.find(&key).unwrap_or_else(|| panic!("no {key}"));
        assert!(hint.name.as_deref().unwrap().starts_with(name), "{hint:?}");
        // A hint with nothing to sit beside is laid out with no size.
        assert!(hint.bounds[2] > 0.0, "{key} is not on screen: {hint:?}");
    }
    // A panel with no shortcut has no hint, and nor does a page with no tabs.
    assert!(tree.find("hint-view-show-todos").is_none());
    harness.assert_accessible();
    hold_alt(&mut harness, false);
    assert!(!harness.has("hint-view-show-changes"));

    let mut elsewhere = Harness::new();
    hold_alt(&mut elsewhere, true);
    assert!(!elsewhere.has("hint-view-show-changes"));
}

#[test]
fn merging_asks_first_and_only_then_asks_the_daemon() {
    let mut harness = on_workspace("daemon-logs");
    let merges = |harness: &Harness| {
        harness
            .daemon
            .requests()
            .iter()
            .filter(|request| matches!(request, ArchcarRequest::MergePullRequest { .. }))
            .count()
    };
    harness.press(Key::Command('m'), PRIMARY_SHIFT);
    assert_eq!(
        harness.state().shell.confirming,
        Some(CommandId::MergePullRequest)
    );
    assert!(harness.snapshot("confirm-dark").exists());
    let tree = harness.dump_tree("confirm");
    let title = command_copy::merge_title(311);
    assert!(tree.find_role("alert-dialog", &title).is_some());
    assert_eq!(merges(&harness), 0, "nothing is sent before the answer");
    harness.assert_accessible();
    harness.click("confirm-cancel");
    assert_eq!(harness.state().shell.confirming, None);
    assert_eq!(merges(&harness), 0);

    harness.press(Key::Command('m'), PRIMARY_SHIFT);
    harness.click("confirm-go");
    assert_eq!(harness.state().shell.confirming, None);
    assert_eq!(merges(&harness), 1);
}

#[test]
fn pushing_asks_first_too_and_archiving_does_not() {
    let mut harness = on_workspace("daemon-logs");
    let sent = |harness: &Harness, wanted: fn(&ArchcarRequest) -> bool| {
        harness.daemon.requests().iter().any(wanted)
    };
    let pushed = |request: &ArchcarRequest| matches!(request, ArchcarRequest::PushBranch { workspace, force: false } if workspace == "daemon-logs");
    harness.press(Key::Command('y'), PRIMARY_SHIFT);
    assert_eq!(
        harness.state().shell.confirming,
        Some(CommandId::PushBranch)
    );
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(harness.state().shell.confirming, None);
    assert!(!sent(&harness, pushed), "the cancelled push was never sent");
    harness.press(Key::Command('y'), PRIMARY_SHIFT);
    harness.click("confirm-go");
    assert!(sent(&harness, pushed));

    harness.press(Key::Command('a'), PRIMARY_SHIFT);
    assert_eq!(harness.state().shell.confirming, None);
    assert!(sent(&harness, |request| {
        matches!(request, ArchcarRequest::ArchiveWorkspace { .. })
    }));
}

#[test]
fn create_pull_request_creates_one() {
    let mut harness = on_workspace(crate::testing::fixtures::FIRST_WORKSPACE);
    assert!(commands::available(
        harness.state(),
        CommandId::CreatePullRequest
    ));
    harness.press(Key::Command('p'), PRIMARY_SHIFT);
    let requests = harness.daemon.requests();
    assert!(
        requests
            .iter()
            .any(|request| matches!(request, ArchcarRequest::CreatePullRequest { .. })),
        "{requests:?}"
    );
}

#[test]
fn the_menu_bar_lists_every_command_under_a_menu() {
    let items = commands::menu::items(&Overrides::default());
    assert_eq!(items.len(), COMMANDS.len());
    for (item, command) in items.iter().zip(COMMANDS) {
        assert_eq!(item.item_id(), command.id.id());
        assert_eq!(item.title(), command.label);
        assert!(item.is_enabled());
        // The system gives a key equivalent to the menu before a text
        // field sees it, so commands that must not fire while typing have
        // none.
        assert_eq!(
            item.key_equivalent_shortcut().is_some(),
            command.while_typing && !command.keys.is_empty(),
            "{:?}",
            command.id
        );
    }
}

fn prefs_file(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "archductor-rune-shell-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("prefs.json")
}

#[test]
fn the_sidebar_comes_back_as_wide_and_as_folded_as_it_was_left() {
    let path = prefs_file("sidebar");
    let start = || {
        Harness::builder()
            .prefs(PrefsStore::file_without_timer(path.clone()))
            .start()
    };
    let mut harness = start();
    assert!(harness.state().shell.sidebar.is_open());
    harness.change(|state| state.shell.sidebar.set_width(300.0));
    harness.click("sidebar-toggle");
    assert!(
        !harness.state().shell.sidebar.is_open(),
        "the button folds it"
    );
    harness.change(flush_prefs);
    drop(harness);

    let mut again = start();
    let sidebar = &again.state().shell.sidebar;
    assert!(!sidebar.is_open(), "still folded");
    assert!((sidebar.width() - 300.0).abs() < f32::EPSILON);
    again.click("sidebar-toggle");
    assert!(again.state().shell.sidebar.is_open());
    assert!(again.has("sidebar-search"), "and its rows are back");
}

#[test]
fn back_forward_and_the_sidebar_toggle_sit_in_the_top_row_of_the_sidebar() {
    let mut harness = on_workspace(fixtures::FIRST_WORKSPACE);
    harness.change(|state| state.os.platform = Platform::MacOs);
    harness.settle();
    let sidebar = harness.state().shell.sidebar.width();
    let rect =
        |harness: &Harness, key: &str| harness.rect(key).unwrap_or_else(|| panic!("no {key}"));

    // In Electron's order, at the end of the row the window buttons are in.
    let [back, forward, toggle] =
        ["nav-back", "nav-forward", "sidebar-toggle"].map(|key| rect(&harness, key));
    let row = rect(&harness, "sidebar-titlebar");
    assert!(
        row[1].abs() < 0.5,
        "the row is the top of the window: {row:?}"
    );
    for [left, top, wide, tall] in [back, forward, toggle] {
        assert!(
            left >= 0.0 && left + wide <= sidebar,
            "inside the sidebar: {left} {wide}"
        );
        assert!(
            top >= row[1] && top + tall <= row[1] + row[3],
            "inside its top row: {top} {tall}"
        );
    }
    assert!(back[0] + back[2] <= forward[0] && forward[0] + forward[2] <= toggle[0]);
    assert!(
        (toggle[0] + toggle[2] - (sidebar - space::RAIL)).abs() < 1.0,
        "the toggle ends at the sidebar's inset: {toggle:?}"
    );

    // The main pane has no bar of its own above the workspace's: that one
    // is the top of the window.
    assert!(
        !harness.has("toolbar"),
        "no toolbar while the sidebar is docked"
    );
    let id = harness
        .state()
        .inventory
        .workspace(fixtures::FIRST_WORKSPACE)
        .unwrap()
        .id;
    let title = rect(&harness, &format!("pane-title-{}", id.0));
    assert!(
        title[1] + title[3] <= size::PANE_BAR,
        "the workspace's name is in the first row of the window: {title:?}"
    );
    assert!(harness.snapshot("titlebar-row-in-sidebar").exists());
    harness.assert_accessible();

    // Folded, there is no sidebar row: the buttons move to a toolbar in the
    // main pane, clear of where the window buttons are.
    harness.click("sidebar-toggle");
    harness.advance(1.0);
    assert!(!harness.state().shell.sidebar.is_open());
    assert!(harness.has("toolbar"));
    let [toggle, back, forward] =
        ["sidebar-toggle", "nav-back", "nav-forward"].map(|key| rect(&harness, key));
    assert!(toggle[0] + toggle[2] <= back[0] && back[0] + back[2] <= forward[0]);
    let tree = harness.tree();
    assert!(
        tree.find_role("button", strings::shell::SHOW_SIDEBAR)
            .is_some()
    );
    assert!(harness.snapshot("titlebar-row-folded").exists());
    harness.assert_accessible();
    harness.click("sidebar-toggle");
    assert!(harness.state().shell.sidebar.is_open());
}

#[test]
fn windows_and_linux_keep_a_toolbar_for_their_window_buttons() {
    let mut harness = on_workspace(fixtures::FIRST_WORKSPACE);
    harness.change(|state| state.os.platform = Platform::Linux);
    harness.settle();
    let sidebar = harness.state().shell.sidebar.width();
    assert!(harness.has("toolbar") && harness.has("window-controls"));
    let [left, _, wide, _] = harness.rect("nav-back").expect("the back button");
    assert!(left + wide <= sidebar, "Back is still in the sidebar's row");
    harness.assert_accessible();
}

#[test]
fn the_back_and_forward_buttons_walk_the_pages_visited() {
    let mut harness = Harness::new();
    harness.click("page-history");
    harness.click("page-attention");
    assert_eq!(*harness.state().nav.current(), Route::Attention);
    harness.click("nav-back");
    assert_eq!(*harness.state().nav.current(), Route::History);
    harness.click("nav-back");
    assert_eq!(*harness.state().nav.current(), Route::Dashboard);
    harness.click("nav-forward");
    harness.click("nav-forward");
    assert_eq!(*harness.state().nav.current(), Route::Attention);

    // Going somewhere new from the middle drops what was ahead.
    harness.click("nav-back");
    harness.click("page-achievements");
    harness.click("nav-forward");
    assert_eq!(*harness.state().nav.current(), Route::Achievements);
}

#[test]
fn a_question_with_a_text_field_sends_nothing_when_escaped_or_cancelled() {
    let renames = |harness: &Harness| {
        harness
            .daemon
            .requests()
            .iter()
            .filter(|request| matches!(request, ArchcarRequest::RenameWorkspace { .. }))
            .count()
    };
    let mut harness = Harness::new();
    harness.secondary_click("workspace-daemon-logs");
    harness.click("context-menu-rename");
    assert!(harness.has("prompt-input"));
    harness.press(Key::Escape, Mods::NONE);
    assert!(!harness.has("prompt-input"), "Escape closes it");

    harness.secondary_click("workspace-daemon-logs");
    harness.click("context-menu-rename");
    harness.click("prompt-cancel");
    assert!(!harness.has("prompt-input"), "so does Cancel");
    assert_eq!(renames(&harness), 0);

    // Confirming with the name unchanged is not a rename either.
    harness.secondary_click("workspace-daemon-logs");
    harness.click("context-menu-rename");
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(renames(&harness), 0);
}
