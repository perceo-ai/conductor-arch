//! The Dashboard against the fake daemon: the board, the task strip, and
//! everything a person can press on them.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::background_tasks::BackgroundTask;
use rune::{Key, Mods};

use super::model::{Badge, board};
use crate::daemon::fake::{FakeDaemon, FakeInventory};
use crate::domain::{Stage, WorkspaceFacts};
use crate::screens::dialogs::{self, Dialog};
use crate::state::Inventory;
use crate::strings::{dashboard as copy, workspaces};
use crate::testing::{Harness, fixtures};
use crate::ui::overlay::CONTEXT_MENU_KEY;

pub(super) fn task(id: i64, title: &str, status: &str) -> BackgroundTask {
    BackgroundTask {
        id,
        repository_name: "conductor".to_owned(),
        workspace_name: Some(fixtures::FIRST_WORKSPACE.to_owned()),
        task_id: None,
        title: title.to_owned(),
        prompt: title.to_owned(),
        provider: "claude".to_owned(),
        status: status.to_owned(),
        run_checks: true,
        open_pr: false,
        draft_pr: true,
        detail: String::new(),
        error: None,
        created_at: "1766400000".to_owned(),
        updated_at: "1766400000".to_owned(),
    }
}

pub(super) fn tasks() -> Vec<BackgroundTask> {
    vec![
        BackgroundTask {
            detail: "Checks passed".to_owned(),
            ..task(1, "Tidy the changelog", "ready")
        },
        BackgroundTask {
            error: Some("The agent stopped before it finished".to_owned()),
            ..task(2, "Bump the lockfile", "failed")
        },
        BackgroundTask {
            detail: "Agent session running".to_owned(),
            ..task(3, "Retry failed payments", "running")
        },
        BackgroundTask {
            repository_name: "storefront".to_owned(),
            workspace_name: None,
            ..task(4, "Shorten the checkout copy", "pending")
        },
    ]
}

/// A daemon that serves `tasks` and accepts a cancel.
pub(super) fn daemon_with_tasks(tasks: Vec<BackgroundTask>) -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(move |request| match request {
        ArchcarRequest::ListBackgroundTasks { .. } => Some(ArchcarResponse::BackgroundTasks {
            tasks: tasks.clone(),
        }),
        ArchcarRequest::CancelBackgroundTask { background_task_id } => {
            Some(ArchcarResponse::BackgroundTaskSaved {
                task: BackgroundTask {
                    detail: "Cancelled by request".to_owned(),
                    ..task(*background_task_id, "Retry failed payments", "cancelled")
                },
            })
        }
        ArchcarRequest::ArchiveWorkspace { .. } | ArchcarRequest::RestoreWorkspace { .. } => {
            Some(ArchcarResponse::Ack)
        }
        _ => None,
    });
    daemon
}

pub(super) fn dashboard(daemon: FakeDaemon, dark: bool) -> Harness {
    let builder = Harness::builder().daemon(daemon);
    let builder = if dark { builder } else { builder.light() };
    // The app opens on the Dashboard, which reads the tasks on its own.
    builder.start()
}

pub(super) fn list_requests(harness: &Harness) -> usize {
    harness
        .daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::ListBackgroundTasks { .. }))
        .count()
}

/// The fixture's workspaces, with every agent session mid-turn.
fn facts() -> Vec<WorkspaceFacts> {
    let mut inventory = Inventory::default();
    inventory.set_workspaces(fixtures::inventory().workspaces);
    inventory.set_agents_at_work(|_| usize::MAX);
    inventory.workspaces().to_vec()
}

#[test]
fn the_board_puts_each_workspace_in_the_column_for_its_stage() {
    let facts = facts();
    let columns = board(&facts, None);
    let stages: Vec<Stage> = columns.iter().map(|column| column.stage).collect();
    assert_eq!(stages, Stage::BOARD);
    let names = |stage: Stage| -> Vec<&str> {
        columns
            .iter()
            .find(|column| column.stage == stage)
            .map(|column| column.cards.iter().map(|card| card.name.as_str()).collect())
            .unwrap_or_default()
    };
    assert_eq!(names(Stage::NeedsYou), ["sidebar-polish"]);
    assert_eq!(names(Stage::Running), ["payments-retry"]);
    assert_eq!(
        names(Stage::Review),
        ["daemon-logs", "fix-flaky-sync", "checkout-copy"]
    );
    assert_eq!(names(Stage::Ready), ["old-experiment", "payments-audit"]);
    assert_eq!(names(Stage::Archived), ["shelved-idea"]);
    // Every card's stage is its column's: one classifier, asked once.
    for column in &columns {
        assert!(column.cards.iter().all(|card| card.stage == column.stage));
    }

    let storefront = board(&facts, Some("storefront"));
    let listed: Vec<&str> = storefront
        .iter()
        .flat_map(|column| column.cards.iter().map(|card| card.name.as_str()))
        .collect();
    assert_eq!(listed, ["payments-audit", "checkout-copy"]);
}

#[test]
fn badges_say_what_is_live_and_what_is_left() {
    let facts = facts();
    let busy = facts
        .iter()
        .find(|facts| facts.name == fixtures::FIRST_WORKSPACE)
        .unwrap();
    assert_eq!(Badge::of(busy), [Badge::Agents(2), Badge::Files(4)]);
    let labels: Vec<String> = Badge::of(busy).iter().map(|badge| badge.label()).collect();
    assert_eq!(labels, ["2 agents", "4 files"]);
    let blocked = WorkspaceFacts {
        blocked_tasks: 1,
        open_tasks: 3,
        open_todos: 2,
        ..busy.clone()
    };
    assert!(Badge::of(&blocked).contains(&Badge::Blocked {
        blocked: 1,
        open: 3
    }));
    assert!(Badge::of(&blocked).contains(&Badge::Todos(2)));
}

#[test]
fn the_board_renders_dark_and_light_with_a_card_in_every_column() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = dashboard(daemon_with_tasks(Vec::new()), dark);
        assert!(harness.snapshot(&format!("dashboard-board-{mode}")).exists());
        harness.assert_accessible();
    }
}

#[test]
fn an_empty_daemon_offers_the_way_to_start() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = dashboard(FakeDaemon::with_inventory(FakeInventory::default()), dark);
        assert!(harness.has("dashboard-empty"));
        assert!(!harness.has("dashboard-board"));
        assert!(harness.has_text(copy::NO_REPOSITORIES));
        harness.snapshot(&format!("dashboard-empty-{mode}"));
        harness.assert_accessible();
    }
    let mut harness = dashboard(FakeDaemon::with_inventory(FakeInventory::default()), true);
    harness.click("dashboard-add-repository");
    assert!(harness.state().overlays.is_open(Dialog::AddRepository.key()));
    assert!(harness.has("add-repository-path"), "the dialog's own field");
    // Closing it puts the keyboard back on the button that opened it.
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(dialogs::on_show(harness.state()), None);
    assert_eq!(harness.focused().as_deref(), Some("dashboard-add-repository"));
}

#[test]
fn columns_are_named_regions_and_cards_are_single_buttons() {
    let mut harness = dashboard(daemon_with_tasks(tasks()), true);
    // Its two agent sessions are alive. Until the daemon says they are
    // mid-turn, that is all they are, and the card is not among the running.
    let parked = harness.dump_tree("dashboard-parked");
    let card = parked
        .find("dashboard-card-payments-retry")
        .expect("the card");
    let summary = card.description.as_deref().unwrap_or_default();
    assert!(!summary.starts_with("Running"), "{summary}");
    assert!(!summary.contains("active agent session"), "{summary}");
    for event in fixtures::agents_at_work(fixtures::FIRST_WORKSPACE, 2) {
        harness.emit(event);
    }
    let tree = harness.dump_tree("dashboard");
    for (key, name, count) in [
        ("dashboard-column-needs-you", "Needs you, 1 workspace", "1"),
        ("dashboard-column-ready", "Ready, 2 workspaces", "2"),
        ("dashboard-column-running", "Running, 1 workspace", "1"),
        ("dashboard-column-review", "Review, 3 workspaces", "3"),
        ("dashboard-column-archived", "Archived, 1 workspace", "1"),
    ] {
        let column = tree.find(key).unwrap_or_else(|| panic!("{key} missing"));
        assert_eq!(column.role, "region", "{key}");
        assert_eq!(column.name.as_deref(), Some(name), "{key}");
        let heading = column
            .walk()
            .find(|node| node.role == "heading")
            .unwrap_or_else(|| panic!("{key} has no heading"));
        assert!(name.starts_with(heading.name.as_deref().unwrap_or("?")));
        assert!(
            column.walk().any(|node| node.name.as_deref() == Some(count)),
            "{key} shows its count as text"
        );
    }
    let card = tree
        .find("dashboard-card-payments-retry")
        .expect("the card");
    assert_eq!(card.role, "button");
    let name = card.name.as_deref().unwrap_or_default();
    assert!(name.starts_with("Payments Retry"), "{name}");
    let summary = card.description.as_deref().unwrap_or_default();
    assert!(summary.starts_with("Running"), "{summary}");
    assert!(summary.contains("2 active agent sessions"), "{summary}");
    assert!(
        !card.walk().skip(1).any(|node| node.can("click")),
        "nothing pressable is nested inside the card"
    );
    let menu = tree
        .find("dashboard-menu-payments-retry-button")
        .expect("the card's menu button");
    assert_eq!(menu.role, "button");
    assert_eq!(menu.name.as_deref(), Some("Actions for Payments Retry"));
    let strip = tree.find("background-tasks").expect("the strip");
    assert_eq!(strip.role, "region");
    assert_eq!(strip.name.as_deref(), Some(copy::TASKS));
    harness.assert_accessible();
}

#[test]
fn a_repository_tab_narrows_the_board_and_offers_a_new_workspace() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    assert!(!harness.has("dashboard-new-workspace"));
    assert!(!harness.has("background-tasks"), "no tasks, every repository");
    harness.click("dashboard-repositories-2");
    assert_eq!(
        harness.state().screens.dashboard.repository.as_deref(),
        Some("storefront")
    );
    assert!(harness.has("dashboard-card-checkout-copy"));
    assert!(!harness.has("dashboard-card-payments-retry"));
    assert!(harness.has("dashboard-new-workspace"));
    assert!(harness.has_text(copy::NO_TASKS), "a repository shows its strip");
    // Both buttons open their dialog for the repository on show.
    harness.click("background-task-new");
    let task = Dialog::BackgroundTask {
        repository: "storefront".into(),
    };
    assert_eq!(dialogs::on_show(harness.state()), Some(task));
    harness.press(Key::Escape, Mods::NONE);
    harness.click("dashboard-new-workspace");
    let workspace = Dialog::NewWorkspace {
        repository: "storefront".into(),
    };
    assert_eq!(dialogs::on_show(harness.state()), Some(workspace));
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(dialogs::on_show(harness.state()), None);

    // A repository that goes away takes its tab with it.
    harness
        .daemon
        .update_inventory(|inventory| inventory.repositories.truncate(1));
    harness.dispatch(crate::update::Msg::Refresh);
    assert!(harness.has("dashboard-card-payments-retry"));
    assert!(!harness.has("dashboard-new-workspace"));
}

#[test]
fn a_card_opens_its_workspace_by_pointer_and_by_keyboard() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    harness.click("dashboard-card-daemon-logs");
    assert_eq!(harness.state().nav.workspace(), Some("daemon-logs"));

    harness.dispatch(crate::update::Msg::Back);
    focus(&mut harness, "dashboard-card-sidebar-polish");
    harness.press(Key::Enter, Mods::default());
    assert_eq!(harness.state().nav.workspace(), Some("sidebar-polish"));
}

#[test]
fn workspace_actions_are_reachable_without_a_right_click() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    // The "more" button beside the card.
    harness.click("dashboard-menu-payments-retry-trigger");
    assert!(harness.has("dashboard-menu-payments-retry-archive"));
    assert!(harness.has("dashboard-menu-payments-retry-delete"));
    assert!(!harness.has("dashboard-menu-payments-retry-restore"));
    harness.click("dashboard-menu-payments-retry-archive");
    assert!(
        harness.has_text(&workspaces::archive_title("Payments Retry")),
        "archiving asks first"
    );
    assert!(!archived(&harness, "payments-retry"));
    assert_eq!(harness.focused().as_deref(), Some("prompt-cancel"));
    harness.click("prompt-confirm");
    assert!(archived(&harness, "payments-retry"));

    // The Menu key on the focused card opens the same menu.
    focus(&mut harness, "dashboard-card-shelved-idea");
    harness.press(Key::ContextMenu, Mods::default());
    harness.click(&format!("{CONTEXT_MENU_KEY}-restore"));
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::RestoreWorkspace { workspace } if workspace == "shelved-idea"
    )));
}

#[test]
fn an_archived_card_does_not_offer_a_split_it_cannot_open() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    harness.click("dashboard-menu-payments-retry-trigger");
    assert!(
        harness.has("dashboard-menu-payments-retry-split-right"),
        "active workspace keeps its splits"
    );
    harness.press(Key::Escape, Mods::default());
    harness.click("dashboard-menu-shelved-idea-trigger");
    assert!(
        harness.has("dashboard-menu-shelved-idea-restore"),
        "the archived card's menu is open"
    );
    harness.snapshot("dashboard-menu-archived-dark");
    assert!(
        !harness.has("dashboard-menu-shelved-idea-split-right"),
        "archived workspace offers no split it cannot open"
    );
    assert!(!harness.has("dashboard-menu-shelved-idea-split-down"));
}

#[test]
fn duplicating_from_a_dashboard_card_returns_focus_to_that_cards_button() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    harness.click("dashboard-menu-payments-retry-trigger");
    harness.click("dashboard-menu-payments-retry-duplicate");
    assert!(harness.has("prompt-input"));
    harness.press(Key::Escape, Mods::default());
    assert_eq!(
        harness.focused().as_deref(),
        Some("dashboard-menu-payments-retry-button"),
        "not the sidebar row — the card's own menu button"
    );
}

#[test]
fn more_actions_from_an_archived_card_does_not_try_to_focus_a_sidebar_row_that_does_not_exist() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    harness.click("dashboard-menu-shelved-idea-trigger");
    harness.click("dashboard-menu-shelved-idea-more");
    assert_eq!(
        dialogs::on_show(harness.state()),
        Some(Dialog::WorkspaceActions {
            workspace: "shelved-idea".to_owned()
        })
    );
    assert_eq!(
        dialogs::opener(harness.state()),
        Some("dashboard-menu-shelved-idea-button"),
        "the dialog gives focus back to the card's button, not a sidebar row"
    );
    harness.press(Key::Escape, Mods::default());
    assert_eq!(
        harness.focused().as_deref(),
        Some("dashboard-menu-shelved-idea-button"),
        "archived workspaces have no sidebar row to return focus to"
    );
    assert_ne!(harness.focused().as_deref(), Some("workspace-shelved-idea"));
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

fn archived(harness: &Harness, name: &str) -> bool {
    harness.daemon.requests().iter().any(|request| {
        matches!(
            request,
            ArchcarRequest::ArchiveWorkspace { workspace, remove_worktree: false }
                if workspace == name
        )
    })
}

#[test]
fn a_card_offers_everything_its_sidebar_row_does() {
    let mut harness = dashboard(daemon_with_tasks(Vec::new()), true);
    harness.click("dashboard-menu-payments-retry-trigger");
    for item in [
        "open",
        "split-right",
        "split-down",
        "pin",
        "rename",
        "duplicate",
        "archive",
        "delete",
        "more",
    ] {
        let key = format!("dashboard-menu-payments-retry-{item}");
        assert!(harness.has(&key), "no {item} in {:?}", harness.keys());
    }
    harness.click("dashboard-menu-payments-retry-more");
    let actions = Dialog::WorkspaceActions {
        workspace: "payments-retry".to_owned(),
    };
    assert_eq!(dialogs::on_show(harness.state()), Some(actions));
}
