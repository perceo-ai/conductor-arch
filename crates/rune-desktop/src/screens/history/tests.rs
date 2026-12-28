//! History against the fake daemon: the filter, the order, and restoring.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, ArchcarWorkspaceSummary};
use rune::{Key, Mods};

use super::model::rows;
use super::{Filter, Msg, update};
use crate::daemon::fake::{FakeDaemon, FakeInventory};
use crate::domain::Stage;
use crate::domain::text::workspace_title;
use crate::screens::dialogs::{self, Dialog};
use crate::state::{Inventory, Route};
use crate::strings::history as copy;
use crate::testing::{Harness, fixtures};

fn history(daemon: FakeDaemon, dark: bool) -> Harness {
    let builder = Harness::builder().daemon(daemon).route(Route::History);
    if dark { builder } else { builder.light() }.start()
}

fn fixture_daemon() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::RestoreWorkspace { .. } => Some(ArchcarResponse::Ack),
        _ => None,
    });
    daemon
}

fn inventory(workspaces: Vec<ArchcarWorkspaceSummary>) -> Inventory {
    let mut inventory = Inventory::default();
    inventory.set_workspaces(workspaces);
    // Every agent session mid-turn.
    inventory.set_agents_at_work(|_| usize::MAX);
    inventory
}

#[test]
fn rows_run_from_most_urgent_to_archived_and_newest_first_within_a_stage() {
    let mut workspaces = fixtures::inventory().workspaces;
    // payments-audit and old-experiment are both ready; make the later one
    // in the daemon's order the more recently changed.
    for workspace in &mut workspaces {
        if workspace.name == "payments-audit" {
            workspace.updated_at = "1766403600".to_owned();
        }
    }
    let inventory = inventory(workspaces);
    let listed = rows(&inventory, Filter::All);
    let order: Vec<(&str, Stage)> = listed
        .iter()
        .map(|row| (row.name.as_str(), row.stage))
        .collect();
    assert_eq!(
        order,
        [
            ("sidebar-polish", Stage::NeedsYou),
            ("payments-retry", Stage::Running),
            ("daemon-logs", Stage::Review),
            ("fix-flaky-sync", Stage::Review),
            ("checkout-copy", Stage::Review),
            ("payments-audit", Stage::Ready),
            ("old-experiment", Stage::Ready),
            ("shelved-idea", Stage::Archived),
        ]
    );
    let names = |filter: Filter| -> Vec<String> {
        rows(&inventory, filter)
            .into_iter()
            .map(|row| row.name)
            .collect()
    };
    assert_eq!(names(Filter::Archived), ["shelved-idea"]);
    assert_eq!(names(Filter::Active).len(), 7);
    assert!(!names(Filter::Active).contains(&"shelved-idea".to_owned()));
}

#[test]
fn a_workspace_being_deleted_is_not_listed() {
    let mut workspaces = fixtures::inventory().workspaces;
    workspaces[0].status = "deleting".to_owned();
    let inventory = inventory(workspaces);
    assert!(
        rows(&inventory, Filter::All)
            .iter()
            .all(|row| row.name != fixtures::FIRST_WORKSPACE)
    );
}

#[test]
fn every_filter_renders_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = history(fixture_daemon(), dark);
        for (filter, name) in [
            (Filter::All, "all"),
            (Filter::Active, "active"),
            (Filter::Archived, "archived"),
        ] {
            harness.change(|app| update(app, Msg::Show(filter)));
            assert!(
                harness
                    .snapshot(&format!("history-{name}-{mode}"))
                    .exists()
            );
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_list_is_named_and_each_row_is_one_button_with_its_actions_beside_it() {
    let harness = history(fixture_daemon(), true);
    let tree = harness.dump_tree("history");
    let list = tree.find("history-list").expect("the list");
    assert_eq!(list.role, "list");
    assert_eq!(list.name.as_deref(), Some(copy::LIST));
    let row = tree.find("history-row-daemon-logs").expect("a row");
    assert_eq!(row.role, "button");
    let name = row.name.as_deref().unwrap_or_default();
    assert!(name.starts_with("Daemon Logs"), "{name}");
    assert_eq!(
        row.description.as_deref(),
        Some("conductor \u{b7} work/daemon-logs \u{b7} Review")
    );
    assert!(
        !row.walk().skip(1).any(|node| node.can("click")),
        "nothing pressable is nested inside the row"
    );
    let menu = tree
        .find("history-menu-daemon-logs-button")
        .expect("the row's menu button");
    assert_eq!(menu.name.as_deref(), Some("Actions for Daemon Logs"));
    let restore = tree
        .find("history-restore-shelved-idea")
        .expect("an archived row offers Restore outright");
    assert_eq!(restore.role, "button");
    assert!(tree.find("history-restore-daemon-logs").is_none());
    let filter = tree.find("history-filter-0").expect("the first filter");
    assert!(filter.has_state("selected") || filter.has_state("checked"), "{filter:?}");
    harness.assert_accessible();
}

#[test]
fn the_filter_narrows_the_list() {
    let mut harness = history(fixture_daemon(), true);
    assert!(harness.has("history-row-shelved-idea"));
    assert!(harness.has("history-row-payments-retry"));
    harness.click("history-filter-1");
    assert_eq!(harness.state().screens.history.filter, Filter::Active);
    assert!(!harness.has("history-row-shelved-idea"));
    harness.click("history-filter-2");
    assert!(harness.has("history-row-shelved-idea"));
    assert!(!harness.has("history-row-payments-retry"));
}

#[test]
fn restoring_is_one_press_and_the_row_leaves_the_archived_list() {
    let mut harness = history(fixture_daemon(), true);
    harness.click("history-filter-2");
    // The daemon restores it; the next read shows it active.
    harness.daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == "shelved-idea" {
                workspace.status = "active".to_owned();
            }
        }
    });
    harness.click("history-restore-shelved-idea");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::RestoreWorkspace { workspace } if workspace == "shelved-idea"
    )));
    assert_eq!(harness.state().overlays.toasts.len(), 1);
    assert!(harness.has("history-empty"));
    assert!(harness.has_text(copy::NO_ARCHIVED));
}

#[test]
fn restoring_waits_until_the_archive_is_done() {
    let mut harness = history(fixture_daemon(), true);
    harness.change(|app| app.inventory.put_away("payments-retry"));
    harness.click("history-filter-2");
    harness.click("history-restore-payments-retry");
    let asked = harness.daemon.requests();
    assert!(
        !asked
            .iter()
            .any(|request| matches!(request, ArchcarRequest::RestoreWorkspace { .. })),
        "the service would refuse it"
    );
    let title = crate::strings::workspaces::still_archiving("Payments Retry");
    assert_eq!(harness.state().overlays.toasts.messages(), [title.as_str()]);
}

#[test]
fn a_refused_restore_says_why() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::RestoreWorkspace { .. } => Some(ArchcarResponse::Error {
            message: "the branch is checked out elsewhere".to_owned(),
        }),
        _ => None,
    });
    let mut harness = history(daemon, true);
    harness.click("history-restore-shelved-idea");
    assert!(harness.has_text(crate::strings::workspaces::RESTORE_FAILED));
    assert!(harness.has("history-restore-shelved-idea"));
}

/// Give keyboard focus to the button with this key, as Tab would.
fn focus(harness: &mut Harness, key: &str) {
    let name = harness
        .dump_tree("focus")
        .find(key)
        .and_then(|node| node.name.clone())
        .expect("a named button");
    harness.focus_by_role("button", &name);
}

#[test]
fn a_row_opens_its_workspace_by_pointer_and_by_keyboard() {
    let mut harness = history(fixture_daemon(), true);
    harness.click("history-row-daemon-logs");
    assert_eq!(harness.state().nav.workspace(), Some("daemon-logs"));
    harness.dispatch(crate::update::Msg::Back);
    focus(&mut harness, "history-row-checkout-copy");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(harness.state().nav.workspace(), Some("checkout-copy"));
}

#[test]
fn deleting_from_the_row_menu_asks_first() {
    let daemon = fixture_daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::DeleteWorkspace { .. } => Some(ArchcarResponse::Ack),
        _ => None,
    });
    let mut harness = history(daemon, true);
    harness.click("history-menu-old-experiment-trigger");
    harness.click("history-menu-old-experiment-delete");
    let deletes = |harness: &Harness| {
        harness.daemon.requests().iter().any(|request| {
            matches!(
                request,
                ArchcarRequest::DeleteWorkspace {
                    workspace,
                    remove_worktree: true,
                    delete_branch: true
                } if workspace == "old-experiment"
            )
        })
    };
    assert!(!deletes(&harness));
    assert!(harness.has_text(&crate::strings::workspaces::delete_detail("work/old-experiment")));
    harness.snapshot("history-delete-confirm");
    harness.click("prompt-confirm");
    assert!(deletes(&harness));
}

#[test]
fn an_empty_daemon_says_there_is_nothing_yet() {
    let mut harness = history(FakeDaemon::with_inventory(FakeInventory::default()), true);
    assert!(harness.has_text(copy::NO_WORKSPACES));
    harness.snapshot("history-empty-dark");
    harness.assert_accessible();
}

#[test]
fn a_row_menu_duplicates_and_opens_beside_like_the_sidebar_does() {
    let daemon = fixture_daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::DuplicateWorkspace { .. } => Some(ArchcarResponse::Ack),
        _ => None,
    });
    let mut harness = history(daemon, true);
    harness.click("history-menu-old-experiment-trigger");
    assert!(harness.has("history-menu-old-experiment-more"));
    harness.click("history-menu-old-experiment-duplicate");
    assert!(harness.has("prompt-input"), "duplicating asks for a name");
    harness.click("prompt-confirm");
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::DuplicateWorkspace { workspace, .. } if workspace == "old-experiment"
    )));

    harness.click("history-menu-old-experiment-trigger");
    harness.click("history-menu-old-experiment-split-right");
    assert_eq!(harness.state().nav.workspace(), Some("old-experiment"));
}

#[test]
fn an_archived_row_does_not_offer_a_split_it_cannot_open() {
    let mut harness = history(fixture_daemon(), true);
    harness.click("history-menu-daemon-logs-trigger");
    assert!(
        harness.has("history-menu-daemon-logs-split-right"),
        "active workspace keeps its splits"
    );
    harness.press(Key::Escape, Mods::default());
    harness.click("history-menu-shelved-idea-trigger");
    assert!(
        harness.has("history-menu-shelved-idea-restore"),
        "the archived row's menu is open"
    );
    assert!(!harness.has("history-menu-shelved-idea-split-right"));
    assert!(!harness.has("history-menu-shelved-idea-split-down"));
}

#[test]
fn opening_a_dialog_from_a_history_row_returns_focus_to_that_row() {
    let mut harness = history(fixture_daemon(), true);
    harness.click("history-menu-daemon-logs-trigger");
    harness.click("history-menu-daemon-logs-more");
    assert_eq!(
        dialogs::on_show(harness.state()),
        Some(Dialog::WorkspaceActions {
            workspace: "daemon-logs".to_owned()
        })
    );
    harness.press(Key::Escape, Mods::default());
    assert_eq!(
        harness.focused().as_deref(),
        Some("history-menu-daemon-logs-button")
    );
}

/// A name that does not fit is shown whole when it is pointed at; one that
/// does fit has nothing to add.
#[test]
fn only_a_name_that_is_cut_shows_whole_on_hover() {
    let long = "persist-the-next-fire-time-of-every-retry-queue-across-deploys-and-restarts-of-the-payments-service-in-all-regions";
    let daemon = fixture_daemon();
    daemon.update_inventory(|inventory| {
        inventory.workspaces = vec![
            fixtures::workspace(1, long, "conductor"),
            fixtures::workspace(2, "short", "conductor"),
        ];
    });
    let mut app = history(daemon, true);
    app.resize(760.0, 600.0);
    app.settle();
    let mut over = |name: &str| {
        let [x, y, _, _] = app.rect(&format!("history-title-{name}")).unwrap();
        app.tooltip_at(x + 4.0, y + 4.0)
    };
    assert_eq!(over(long).as_deref(), Some(workspace_title(long).as_str()));
    assert_eq!(over("short"), None);
    app.snapshot("names-history");
}
