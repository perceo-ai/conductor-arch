//! The sidebar, driven through the harness against the fake daemon: what it
//! lists and how it follows the daemon. What its menus do is tested beside
//! `update`, the machine switcher beside `machine`, and its looks beside
//! `view`; the helpers at the foot of this file are shared with those.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use crate::daemon::DaemonId;
use crate::domain::WorkspaceId;
use crate::screens::dialogs::Dialog;
use crate::state::{Connection, Load, Route};
use crate::strings::sidebar as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::{Msg, update};

/// A workspace was added or removed, as the daemon announces it.
fn inventory_changed() -> ArchcarEvent {
    ArchcarEvent::InventoryChanged {
        scope: "workspaces".to_owned(),
        workspace: None,
        repository: None,
    }
}

#[test]
fn renders_dark_and_light() {
    let mut dark = Harness::new();
    let path = dark.snapshot("sidebar-dark");
    assert!(path.exists());
    let mut light = Harness::builder().light().start();
    assert!(light.snapshot("sidebar-light").exists());
}

#[test]
fn lists_pages_archductors_and_workspaces_by_repository() {
    let harness = Harness::new();
    assert_eq!(*harness.state().inventory.load(), Load::Ready);
    assert_eq!(harness.state().connection, Connection::Connected);
    let tree = harness.dump_tree("sidebar");
    for key in [
        "page-dashboard",
        "page-attention",
        "page-history",
        "page-settings",
        "page-achievements",
        "page-usage",
        "page-schedules",
        "sidebar-search",
        "archductors",
        "archductor-1",
        "archductor-2",
        "repository-conductor",
        "repository-storefront",
        "workspace-payments-retry",
        "workspace-checkout-copy",
    ] {
        assert!(
            tree.find(key).is_some(),
            "{key} missing; have {:?}",
            harness.keys()
        );
    }
    assert!(
        tree.find("workspace-shelved-idea").is_none(),
        "archived workspaces are not listed"
    );
    let conductor = tree.find("repository-conductor").unwrap();
    assert_eq!(conductor.role, "group");
    assert_eq!(conductor.name.as_deref(), Some("conductor"));
    assert!(conductor.find("workspace-daemon-logs").is_some());
    assert!(conductor.find("workspace-checkout-copy").is_none());
    harness.assert_accessible();
}

#[test]
fn rows_say_what_their_glyphs_show() {
    let harness = Harness::new();
    let tree = harness.tree();
    let waiting = tree.find("workspace-sidebar-polish").unwrap();
    assert_eq!(waiting.name.as_deref(), Some("Sidebar Polish"));
    assert!(
        waiting
            .description
            .as_deref()
            .unwrap()
            .contains(copy::AWAITING_INPUT),
        "{waiting:?}"
    );
    let failing = tree.find("workspace-daemon-logs").unwrap();
    assert!(
        failing
            .description
            .as_deref()
            .unwrap()
            .starts_with("Checks failing")
    );
    let watcher = tree.find("archductor-1").unwrap();
    assert!(
        watcher
            .description
            .as_deref()
            .unwrap()
            .contains(copy::ARCHDUCTOR_NEEDS_YOU)
    );
}

#[test]
fn clicking_a_workspace_opens_its_screen() {
    let mut harness = Harness::new();
    harness.click("workspace-daemon-logs");
    assert_eq!(
        *harness.state().nav.current(),
        Route::Workspace {
            name: "daemon-logs".into()
        }
    );
    assert!(harness.has("workspace-panes"));
    assert!(
        harness
            .tree()
            .find("workspace-daemon-logs")
            .unwrap()
            .has_state("selected")
    );
    harness.click("nav-back");
    assert_eq!(*harness.state().nav.current(), Route::Dashboard);
    harness.click("archductor-1");
    assert_eq!(*harness.state().nav.current(), Route::Archductor { id: 1 });
    harness.click("page-settings");
    assert_eq!(*harness.state().nav.current(), Route::Settings);
    harness.snapshot("sidebar-settings-selected");
}

#[test]
fn the_search_row_opens_the_search_in_the_middle_of_the_window() {
    let mut harness = Harness::new();
    assert!(!harness.has("sidebar-filter"), "no field in the sidebar");
    let tree = harness.tree();
    let row = tree.find("sidebar-search").expect("the Search row");
    assert_eq!(row.role, "button", "{row:?}");
    assert_eq!(row.name.as_deref(), Some(copy::SEARCH));

    harness.click("sidebar-search");
    assert!(harness.state().shell.palette.open);
    assert_eq!(
        harness.focused().as_deref(),
        Some(crate::shell::palette::INPUT),
        "the caret is in the search field"
    );
    // The field is wider than the sidebar it was opened from, and in the
    // middle of the window.
    let [left, _, width, _] = harness
        .rect(crate::shell::palette::INPUT)
        .expect("the search field");
    let (window, _) = crate::theme::size::WINDOW_DEFAULT;
    assert!(
        width > harness.state().shell.sidebar.width(),
        "the search field is {width} wide"
    );
    assert!(
        (left + width / 2.0 - window / 2.0).abs() < 1.0,
        "the search field spans {left}..{} of a {window} window",
        left + width
    );

    // It finds a workspace by name; the sidebar goes on listing them all.
    harness.press(rune::Key::Text("pay".into()), rune::Mods::NONE);
    let found = crate::shell::palette::Model::build(harness.state()).entries;
    assert!(
        found.iter().any(|entry| entry.target
            == crate::shell::palette::Target::Workspace("payments-retry".into())),
        "{found:?}"
    );
    assert!(
        harness.has("workspace-daemon-logs"),
        "nothing is filtered away"
    );
    harness.assert_accessible();
    harness.press(rune::Key::Escape, rune::Mods::NONE);
    assert!(!harness.state().shell.palette.open);
}

#[test]
fn folding_a_section_hides_its_rows_and_is_remembered() {
    let mut harness = Harness::new();
    harness.dispatch(Msg::ToggleSection("repository-conductor".into()));
    assert!(!harness.has("workspace-daemon-logs"));
    assert!(harness.has("workspace-checkout-copy"));
    assert!(
        harness
            .state()
            .prefs
            .view(&DaemonId::Local)
            .collapsed_sections
            .contains("repository-conductor")
    );
    harness.dispatch(Msg::ToggleSection("repository-conductor".into()));
    assert!(harness.has("workspace-daemon-logs"));
}

#[test]
fn clicking_the_archductors_heading_folds_and_unfolds_its_rows() {
    let mut harness = Harness::new();
    harness.click("archductors-heading");
    assert!(!harness.has("archductor-1"), "the click folded the section");
    assert!(!harness.has("archductor-2"));
    assert!(folded(&harness, "archductors"));
    harness.click("archductors-heading");
    assert!(harness.has("archductor-1"), "a second click unfolded it");
    assert!(harness.has("archductor-2"));
    assert!(!folded(&harness, "archductors"));
}

#[test]
fn clicking_a_repository_heading_folds_and_unfolds_its_workspaces() {
    let mut harness = Harness::new();
    harness.click("repository-conductor-heading");
    assert!(
        !harness.has("workspace-daemon-logs"),
        "the click folded the repository"
    );
    assert!(harness.has("workspace-checkout-copy"), "only that one");
    assert!(folded(&harness, "repository-conductor"));
    harness.click("repository-conductor-heading");
    assert!(
        harness.has("workspace-daemon-logs"),
        "a second click unfolded it"
    );
    assert!(!folded(&harness, "repository-conductor"));
}

#[test]
fn the_archductors_heading_button_does_not_fold_the_section() {
    let mut harness = Harness::new();
    harness.click("new-archductor");
    assert!(
        harness.state().overlays.is_open("archductor-create"),
        "the button did its own job"
    );
    assert!(!folded(&harness, "archductors"));
    harness.press(rune::Key::Escape, rune::Mods::NONE);
    assert!(harness.has("archductor-1"));
    assert!(harness.has("archductor-2"));
}

#[test]
fn a_repository_headings_buttons_do_not_fold_it() {
    let mut harness = Harness::new();
    harness.click("repository-conductor-new-workspace");
    let new_workspace = Dialog::NewWorkspace {
        repository: String::new(),
    };
    assert!(
        harness.state().overlays.is_open(new_workspace.key()),
        "the button did its own job"
    );
    assert!(!folded(&harness, "repository-conductor"));
    harness.press(rune::Key::Escape, rune::Mods::NONE);
    assert!(harness.has("workspace-daemon-logs"));

    harness.click("repository-conductor-menu-trigger");
    assert!(
        harness.has("repository-conductor-menu-fold"),
        "the menu opened"
    );
    assert!(!folded(&harness, "repository-conductor"));
    harness.press(rune::Key::Escape, rune::Mods::NONE);
    assert!(harness.has("workspace-daemon-logs"));
}

fn folded(harness: &Harness, section: &str) -> bool {
    harness
        .state()
        .prefs
        .view(&DaemonId::Local)
        .collapsed_sections
        .contains(section)
}

#[test]
fn a_daemon_event_refreshes_the_lists() {
    let mut harness = Harness::new();
    harness.daemon.update_inventory(|inventory| {
        inventory
            .workspaces
            .push(fixtures::workspace(9, "brand-new", "storefront"));
        inventory.archductors.clear();
    });
    assert!(
        !harness.has("workspace-brand-new"),
        "nothing changes until the daemon says so"
    );
    harness.emit(inventory_changed());
    assert!(harness.has("workspace-brand-new"));
    assert!(harness.has_text(copy::NO_ARCHDUCTORS));
}

#[test]
fn a_deleted_workspace_leaves_the_screen_and_the_history() {
    let mut harness = Harness::builder()
        .route(Route::Workspace {
            name: "daemon-logs".into(),
        })
        .start();
    harness.daemon.update_inventory(|inventory| {
        inventory
            .workspaces
            .retain(|workspace| workspace.name != "daemon-logs");
    });
    harness.emit(inventory_changed());
    assert_eq!(*harness.state().nav.current(), Route::Dashboard);
}

#[test]
fn a_rename_is_followed_everywhere() {
    let mut harness = Harness::builder()
        .route(Route::Workspace {
            name: "daemon-logs".into(),
        })
        .start();
    harness.dispatch(Msg::TogglePin("daemon-logs".into()));
    harness.daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == "daemon-logs" {
                workspace.name = "daemon-journal".into();
            }
        }
    });
    harness.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: "daemon-logs".into(),
        new_name: "daemon-journal".into(),
    });
    assert_eq!(harness.state().nav.workspace(), Some("daemon-journal"));
    assert!(
        harness
            .state()
            .prefs
            .view(&DaemonId::Local)
            .pinned_workspaces
            .contains(&WorkspaceId(3)),
        "the pin is on the workspace, whatever it is called"
    );
    assert!(
        harness
            .tree()
            .find("workspace-daemon-journal")
            .unwrap()
            .has_state("selected")
    );
}

#[test]
fn a_read_that_predates_a_rename_does_not_drop_the_route() {
    let mut harness = Harness::builder()
        .route(Route::Workspace {
            name: "daemon-logs".into(),
        })
        .start();
    let daemon = harness.daemon.clone();
    harness.change(|state| {
        // A read starts and sees the old name...
        update(state, Msg::Refresh);
        // ...then the daemon renames the workspace and says so, before that
        // read's answer has been applied.
        daemon.update_inventory(|inventory| {
            for workspace in &mut inventory.workspaces {
                if workspace.name == "daemon-logs" {
                    workspace.name = "daemon-journal".into();
                }
            }
        });
        update(
            state,
            Msg::Daemon(Box::new(ArchcarEvent::WorkspaceRenamed {
                old_name: "daemon-logs".into(),
                new_name: "daemon-journal".into(),
            })),
        );
    });
    assert_eq!(harness.state().nav.workspace(), Some("daemon-journal"));
    assert!(harness.has("workspace-daemon-journal"));
}

#[test]
fn an_unreachable_daemon_says_so_and_recovers() {
    let daemon = FakeDaemon::new();
    daemon.set_unreachable(Some("connection refused"));
    let mut harness = Harness::builder().daemon(daemon).start();
    assert!(matches!(harness.state().connection, Connection::Lost(_)));
    assert!(harness.has("sidebar-notice"));
    harness.snapshot("sidebar-unreachable");

    harness.daemon.set_unreachable(None);
    harness.daemon.set_inventory(fixtures::inventory());
    harness.dispatch(Msg::Connected);
    assert_eq!(harness.state().connection, Connection::Connected);
    assert!(!harness.has("sidebar-notice"));
    assert!(harness.has("workspace-payments-retry"));
}

#[test]
fn refreshes_do_not_pile_up() {
    let mut harness = Harness::new();
    let before = harness.daemon.requests().len();
    harness.change(|state| {
        for _ in 0..10 {
            update(state, Msg::Refresh);
        }
    });
    let lists = harness
        .daemon
        .requests()
        .iter()
        .skip(before)
        .filter(|request| matches!(request, ArchcarRequest::ListWorkspaces))
        .count();
    assert!(
        lists <= 2,
        "ten refreshes in one tick read the inventory {lists} times"
    );
}

/// A daemon on the fixtures that agrees to whatever the sidebar's menus ask.
pub(super) fn agreeable() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| {
        matches!(
            request,
            ArchcarRequest::RenameWorkspace { .. }
                | ArchcarRequest::DuplicateWorkspace { .. }
                | ArchcarRequest::ArchiveWorkspace { .. }
                | ArchcarRequest::RestoreWorkspace { .. }
                | ArchcarRequest::DeleteWorkspace { .. }
                | ArchcarRequest::RemoveRepository { .. }
                | ArchcarRequest::RenameArchductor { .. }
                | ArchcarRequest::DeleteArchductor { .. }
                | ArchcarRequest::SetArchductorWatchPaused { .. }
        )
        .then_some(ArchcarResponse::Ack)
    });
    daemon
}

/// The workspace rows under a repository, top to bottom, by key.
pub(super) fn rows_of(harness: &Harness, repository: &str) -> Vec<String> {
    let tree = harness.tree();
    let group = tree
        .find(&format!("repository-{repository}"))
        .unwrap_or_else(|| panic!("no group for {repository}"));
    group
        .walk()
        .filter_map(|node| node.key.clone())
        .filter(|key| key.starts_with("workspace-"))
        .collect()
}

/// What the sidebar asked the daemon to change, leaving out the reads.
pub(super) fn changes(harness: &Harness) -> Vec<ArchcarRequest> {
    harness
        .daemon
        .requests()
        .into_iter()
        .filter(|request| {
            !matches!(
                request,
                ArchcarRequest::ListRepositories
                    | ArchcarRequest::ListWorkspaces
                    | ArchcarRequest::ListArchductors {}
                    | ArchcarRequest::GetSettingsSource { .. }
                    // Read at startup for the marks on tabs, the dashboard and the setup gate.
                    | ArchcarRequest::ListChatStops { .. }
                    | ArchcarRequest::ListBackgroundTasks { .. }
                    | ArchcarRequest::GetSetupReadiness { .. }
            )
        })
        .collect()
}
