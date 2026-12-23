//! The background-task strip: what it lists, cancelling, opening, and
//! keeping up with the daemon.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};
use archductor_core::background_tasks::BackgroundTask;

use super::super::model::visible_tasks;
use super::super::tests::{daemon_with_tasks, dashboard, list_requests, task, tasks};
use super::super::update::TASK_REFRESH_SECONDS;
use super::super::{Msg, update};
use crate::domain::BackgroundTaskFacts;
use crate::state::Route;
use crate::strings::dashboard as copy;
use crate::testing::{Harness, fixtures};
use crate::theme::size;

#[test]
fn the_strip_lists_everything_under_way_and_the_last_three_finished() {
    let mut records = tasks();
    records.extend([
        task(5, "Older", "cancelled"),
        task(6, "Newer", "ready"),
        task(7, "Newest", "failed"),
    ]);
    let facts: Vec<BackgroundTaskFacts> = records
        .iter()
        .map(BackgroundTaskFacts::from_record)
        .collect();
    let ids = |repository: Option<&str>| -> Vec<i64> {
        visible_tasks(&facts, repository)
            .iter()
            .map(|task| task.id)
            .collect()
    };
    assert_eq!(ids(None), [3, 4, 5, 6, 7]);
    assert_eq!(ids(Some("conductor")), [3, 5, 6, 7]);
    assert_eq!(ids(Some("storefront")), [4]);
    assert_eq!(ids(Some("elsewhere")), Vec::<i64>::new());
}

#[test]
fn the_task_strip_renders_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = dashboard(daemon_with_tasks(tasks()), dark);
        assert!(harness.has("background-tasks"));
        harness.snapshot(&format!("dashboard-tasks-{mode}"));
        harness.click("dashboard-repositories-1");
        harness.snapshot(&format!("dashboard-tasks-repository-{mode}"));
        harness.click("background-task-cancel-3");
        harness.snapshot(&format!("dashboard-cancel-task-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn cancelling_a_task_asks_first_and_keeps_it_when_told_to() {
    let mut harness = dashboard(daemon_with_tasks(tasks()), true);
    let cancels = |harness: &Harness| {
        harness
            .daemon
            .requests()
            .iter()
            .filter(|request| matches!(request, ArchcarRequest::CancelBackgroundTask { .. }))
            .count()
    };
    assert!(
        !harness.has("background-task-cancel-1"),
        "a finished task cannot be cancelled"
    );
    harness.click("background-task-cancel-3");
    assert!(harness.has_text(&copy::cancel_title("Retry failed payments")));
    assert!(harness.has_text(copy::KEEP_RUNNING));
    harness.click("prompt-cancel");
    assert_eq!(cancels(&harness), 0, "backing out cancels nothing");

    harness.click("background-task-cancel-3");
    harness.click("prompt-confirm");
    assert_eq!(cancels(&harness), 1);
    assert!(
        !harness.has("background-task-cancel-3"),
        "the row shows the task as cancelled"
    );
    assert!(harness.state().screens.dashboard.cancelling.is_empty());
}

#[test]
fn a_task_row_opens_its_workspace() {
    let mut harness = dashboard(daemon_with_tasks(tasks()), true);
    assert!(
        !harness.has("background-task-open-4"),
        "a task with no workspace yet has nothing to open"
    );
    harness.click("background-task-open-3");
    assert_eq!(
        harness.state().nav.current(),
        &Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned()
        }
    );
}

#[test]
fn the_strip_follows_announcements_and_rereads_while_a_task_is_under_way() {
    let mut harness = dashboard(daemon_with_tasks(tasks()), true);
    let read = list_requests(&harness);
    harness.emit(ArchcarEvent::BackgroundTaskUpdated {
        task: BackgroundTask {
            detail: "Running the test suite".to_owned(),
            ..task(3, "Retry failed payments", "checking")
        },
    });
    assert!(harness.has_text("Running the test suite"));
    assert_eq!(list_requests(&harness), read, "an announcement needs no read");

    harness.advance(TASK_REFRESH_SECONDS + 0.5);
    assert!(
        list_requests(&harness) > read,
        "a task under way is re-read on the timer"
    );

    // Away from the Dashboard nothing is read.
    harness.dispatch(crate::update::Msg::Navigate(Route::History));
    let read = list_requests(&harness);
    harness.advance(TASK_REFRESH_SECONDS * 3.0);
    assert_eq!(list_requests(&harness), read);
}

#[test]
fn a_failed_read_keeps_the_tasks_and_says_so() {
    let daemon = daemon_with_tasks(tasks());
    let mut harness = dashboard(daemon, true);
    harness.daemon.set_unreachable(Some("no route"));
    harness.change(|app| update(app, Msg::LoadTasks));
    assert!(harness.has("background-tasks-failed"));
    assert!(harness.has("background-task-3"), "what was known stays on show");
}

#[test]
fn a_read_overtaken_by_an_announcement_is_asked_again() {
    let mut harness = dashboard(daemon_with_tasks(tasks()), true);
    let read = list_requests(&harness);
    harness.change(|app| {
        let late = task(9, "Late arrival", "running");
        update(app, Msg::TaskChanged(Box::new(late)));
        // The answer to a read that began before the announcement.
        update(app, Msg::TasksLoaded(Ok(Vec::new())));
    });
    assert!(
        list_requests(&harness) > read,
        "the older answer is not trusted"
    );
    assert_eq!(
        harness.state().screens.dashboard.tasks.len(),
        tasks().len(),
        "the fresh answer is shown"
    );
}

#[test]
fn many_tasks_scroll_inside_the_strip_and_leave_the_board_in_view() {
    let many = (1..=30)
        .map(|id| task(id, "Queued work", "running"))
        .collect();
    let harness = dashboard(daemon_with_tasks(many), true);
    let tree = harness.dump_tree("dashboard-many-tasks");
    let list = tree
        .find_role("list", copy::TASKS)
        .expect("the list of tasks");
    assert!(list.bounds[3] <= size::POPUP_MAX_HEIGHT, "{:?}", list.bounds);
    let window = tree.bounds;
    let board = tree.find("dashboard-board").expect("the board");
    assert!(
        board.bounds[1] < window[1] + window[3],
        "the board starts inside the window: {:?}",
        board.bounds
    );
}
