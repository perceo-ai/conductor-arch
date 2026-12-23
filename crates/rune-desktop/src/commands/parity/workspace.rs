//! The commands about the workspace on screen, and the keys of the
//! commands its screen owns.

use std::path::PathBuf;

use rune::{Key, Mods};

use super::{Id, MOD, MOD_ALT, MOD_SHIFT, MOD_SHIFT_ALT, focus_is_in, on, open_dialog};
use crate::commands::{CommandId, available};
use crate::daemon::DaemonId;
use crate::os::host::HostCall;
use crate::screens::dialogs::{self, Dialog};
use crate::screens::workspace::PaneMenu;
use crate::state::Route;
use crate::strings::commands as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

#[test]
fn add_repository_and_new_workspace_open_their_dialogs() {
    let mut harness = Harness::new();
    harness.press(Key::Command('a'), MOD_ALT);
    assert!(open_dialog(&harness, &Dialog::AddRepository));
    harness.press(Key::Escape, Mods::NONE);
    assert!(!open_dialog(&harness, &Dialog::AddRepository));

    // Away from a workspace, a new one starts in the first repository.
    let new_workspace = |repository: &str| Dialog::NewWorkspace {
        repository: repository.to_owned(),
    };
    harness.press(Key::Command('n'), MOD);
    assert!(open_dialog(&harness, &new_workspace("conductor")));
    harness.press(Key::Escape, Mods::NONE);

    // On a workspace, it starts in that workspace's repository.
    let mut harness = on("checkout-copy");
    harness.press(Key::Command('n'), MOD_SHIFT);
    assert!(open_dialog(&harness, &new_workspace("storefront")));
}

#[test]
fn new_workspace_needs_a_repository() {
    let daemon = FakeDaemon::with_inventory(crate::daemon::fake::FakeInventory::default());
    let mut harness = Harness::builder().daemon(daemon).start();
    assert!(!available(harness.state(), Id::NewWorkspace));
    harness.press(Key::Command('n'), MOD);
    assert_eq!(dialogs::on_show(harness.state()), None);
    assert!(available(harness.state(), Id::AddRepository));
}

#[test]
fn workspace_actions_opens_for_the_workspace_on_screen_only() {
    let mut harness = Harness::new();
    assert!(!available(harness.state(), Id::WorkspaceActions));
    harness.press(Key::Command('a'), MOD_SHIFT_ALT);
    assert_eq!(dialogs::on_show(harness.state()), None);

    let mut harness = on(fixtures::FIRST_WORKSPACE);
    harness.press(Key::Command('a'), MOD_SHIFT_ALT);
    let dialog = Dialog::WorkspaceActions {
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
    };
    assert!(open_dialog(&harness, &dialog));
    harness.assert_accessible();
}

#[test]
fn open_workspace_folder_asks_the_file_manager_and_not_for_another_machine() {
    let mut harness = on(fixtures::FIRST_WORKSPACE);
    let path = harness
        .state()
        .inventory
        .workspace(fixtures::FIRST_WORKSPACE)
        .map(|workspace| PathBuf::from(&workspace.path))
        .unwrap();
    harness.state().os.host.create(&path);
    harness.press(Key::Command('o'), MOD);
    let calls = harness.state().os.host.calls();
    assert!(calls.contains(&HostCall::OpenPath(path)), "{calls:?}");

    // The folder of a workspace on another machine is not on this one.
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_identity(DaemonId::Saved("studio".into()));
    let mut remote = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        })
        .start();
    assert!(!available(remote.state(), Id::OpenWorkspaceFolder));
    remote.press(Key::Command('o'), MOD);
    assert_eq!(remote.state().os.host.calls(), []);
}

#[test]
fn copy_link_copies_the_pull_request_or_else_the_folder() {
    // daemon-logs has pull request 311.
    let mut harness = on("daemon-logs");
    let url = harness
        .state()
        .inventory
        .workspace_summary("daemon-logs")
        .and_then(|summary| summary.pull_request_url.clone())
        .unwrap();
    harness.press(Key::Command('c'), MOD_SHIFT);
    assert_eq!(harness.take_copied(), Some(url));
    assert!(harness.has_text(copy::PULL_REQUEST_LINK_COPIED));

    let mut harness = on("payments-audit");
    let path = harness
        .state()
        .inventory
        .workspace("payments-audit")
        .map(|workspace| workspace.path.clone())
        .unwrap();
    harness.press(Key::Command('c'), MOD_SHIFT);
    assert_eq!(harness.take_copied(), Some(path));
    assert!(harness.has_text(copy::WORKSPACE_PATH_COPIED));
}

#[test]
fn open_workspace_in_opens_the_panes_menu_with_or_without_a_pull_request() {
    let mut harness = on("daemon-logs");
    let id = harness
        .state()
        .inventory
        .workspace("daemon-logs")
        .map(|workspace| workspace.id)
        .unwrap();
    harness.press(Key::Command('o'), MOD_SHIFT);
    assert_eq!(
        harness.state().screens.workspace.menu,
        Some(PaneMenu::OpenIn(id))
    );
    // The open menu has the keyboard; Escape closes it.
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(harness.state().screens.workspace.menu, None);

    // With no pull request the menu still lists the file manager and each
    // editor, as the Electron app's did, so the shortcut still opens it.
    let mut harness = on("payments-audit");
    let id = harness
        .state()
        .inventory
        .workspace("payments-audit")
        .map(|workspace| workspace.id)
        .unwrap();
    assert!(available(harness.state(), Id::OpenWorkspaceIn));
    harness.press(Key::Command('o'), MOD_SHIFT);
    assert_eq!(
        harness.state().screens.workspace.menu,
        Some(PaneMenu::OpenIn(id))
    );
    assert!(harness.has(&format!("pane-open-{}-folder-0", id.0)));
    assert!(!harness.has(&format!("pane-open-{}-pull-request", id.0)));
}

#[test]
fn focus_workspace_moves_the_keyboard_from_the_sidebar_into_the_pane() {
    let mut harness = on(fixtures::FIRST_WORKSPACE);
    let pane = crate::screens::workspace::pane_key(crate::domain::WorkspaceId(1));
    harness.press(Key::Command('f'), MOD_SHIFT);
    assert!(focus_is_in(&harness, "sidebar-filter"));
    assert!(!focus_is_in(&harness, &pane));
    harness.press(Key::Command('l'), MOD_ALT);
    assert!(focus_is_in(&harness, &pane), "{:?}", harness.focused());
    assert!(!focus_is_in(&harness, "sidebar-filter"));
    assert!(!available(Harness::new().state(), Id::FocusWorkspace));
}

/// What a person could see or the daemon could hear change. Folding the
/// terminal dock changes only its height, which the tree does not print,
/// so the dock's state is read beside it.
fn fingerprint(harness: &Harness) -> String {
    let state = harness.state();
    format!(
        "{:?}|{:?}|{:?}|{}|{}|{}",
        harness.tree(),
        harness.focused(),
        state.nav.current(),
        harness.daemon.requests().len(),
        state.overlays.toasts.len(),
        state.prefs.window.terminal_dock_open,
    )
}

#[test]
fn the_keys_of_every_screen_command_reach_the_workspace_screen() {
    // Each of these is available on a plain workspace, and pressing its
    // keys changes something a person can see. They run one after another
    // on the same window, so each row starts from what the last one left:
    // "Show changes" comes after another panel was shown, and "Edit layout"
    // is last because edit mode has its own keys.
    let cases: [(CommandId, Key, Mods); 12] = [
        (Id::ShowFiles, Key::Command('f'), MOD_ALT),
        (Id::ShowChecks, Key::Command('c'), MOD_SHIFT_ALT),
        (Id::ShowSummary, Key::Command('n'), MOD_ALT),
        (Id::ShowChanges, Key::Command('d'), MOD_SHIFT),
        (Id::NextPanel, Key::Right, MOD_ALT),
        (Id::PreviousPanel, Key::Left, MOD_ALT),
        (Id::NextPanel, Key::Command(']'), MOD_SHIFT),
        (Id::PreviousPanel, Key::Command('['), MOD_SHIFT),
        (Id::ToggleTerminal, Key::Command('j'), MOD),
        (Id::ToggleRightPanel, Key::Command('b'), MOD_ALT),
        (Id::StartReview, Key::Command('r'), MOD_SHIFT),
        (Id::EditLayout, Key::Command('l'), MOD_SHIFT),
    ];
    let mut harness = on(fixtures::FIRST_WORKSPACE);
    for (id, key, mods) in &cases {
        let (id, mods) = (*id, *mods);
        assert!(available(harness.state(), id), "{id:?} cannot run");
        let before = fingerprint(&harness);
        harness.press(key.clone(), mods);
        assert!(
            fingerprint(&harness) != before,
            "{id:?} ({key:?}) did nothing"
        );
    }
    // And none of them runs where there is no workspace.
    let home = Harness::new();
    for (id, _, _) in &cases {
        assert!(!available(home.state(), *id), "{id:?} on the dashboard");
    }
}

#[test]
fn next_panel_walks_every_panel_and_previous_walks_back() {
    let mut harness = on(fixtures::FIRST_WORKSPACE);
    let shown = |harness: &Harness| harness.state().screens.workspace.workbench.current;
    let mut seen = Vec::new();
    // Twelve panels exist, so a walk that has not come round by then is lost.
    for _ in 0..=12 {
        harness.press(Key::Right, MOD_ALT);
        let panel = shown(&harness).expect("a panel came to the front");
        if seen.contains(&panel) {
            break;
        }
        seen.push(panel);
    }
    assert!(seen.len() > 2, "pressing again moves on: {seen:?}");
    assert_eq!(shown(&harness), seen.first().copied(), "and wraps");
    harness.press(Key::Left, MOD_ALT);
    assert_eq!(shown(&harness), seen.last().copied(), "previous wraps back");
}
