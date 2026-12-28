//! The Schedules page against a fake daemon that keeps three schedules.

use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::schedules::{
    RunState, Schedule, ScheduleRun, ScheduleSpec, Schedules, Target, Weekday, When,
};

use crate::domain::{ChatId, WorkspaceId};
use crate::screens::dialogs::{self, Dialog};
use crate::screens::host_setup;
use crate::state::Route;
use crate::strings::schedules as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::ui;

const HOUR: i64 = 3_600;

fn run(id: i64, schedule_id: i64, state: RunState, ago: i64, note: &str) -> ScheduleRun {
    let at = ui::now() - ago;
    ScheduleRun {
        id,
        schedule_id,
        due_at: at,
        by_hand: false,
        state,
        note: note.to_owned(),
        started_at: Some(at),
        ended_at: (!state.is_open()).then_some(at + 240),
        workspace: None,
        thread_id: None,
        result: None,
        held: false,
    }
}

fn schedule(id: i64, name: &str, prompt: &str, when: When, target: Target, place: &str) -> Schedule {
    Schedule {
        id,
        spec: ScheduleSpec {
            name: name.to_owned(),
            prompt: prompt.to_owned(),
            when,
            target,
        },
        place: place.to_owned(),
        paused: false,
        paused_because: None,
        next_at: None,
        last_run: None,
    }
}

fn new_workspace(draft_pr: bool) -> Target {
    Target::NewWorkspace {
        repository: "conductor".to_owned(),
        provider: "claude".to_owned(),
        model: None,
        draft_pr,
    }
}

/// One that waits for its time, one at work, and one that paused itself.
#[must_use]
pub fn list() -> Schedules {
    let morning = Schedule {
        last_run: Some(ScheduleRun {
            workspace: Some(fixtures::FIRST_WORKSPACE.to_owned()),
            thread_id: Some(7),
            result: Some(
                "Two new issues came in. One is a real bug: a payment is retried after it was \
                 refused. I fixed it and added a test."
                    .to_owned(),
            ),
            ..run(11, 1, RunState::Done, 22 * HOUR, "Finished, with a draft pull request")
        }),
        ..schedule(
            1,
            "Morning look",
            "Look at the issues that came in since yesterday, and fix what is small and clear.",
            When::Weekday { hour: 9, minute: 0 },
            new_workspace(true),
            "conductor",
        )
    };
    let inbox = Schedule {
        last_run: Some(run(21, 2, RunState::Working, 90, "The agent is at work")),
        ..schedule(
            2,
            "Inbox",
            "Anything new that needs me?",
            When::Hour { minute: 15 },
            Target::Chat { thread_id: 31 },
            "Support inbox in sidebar-polish",
        )
    };
    let dependencies = Schedule {
        paused: true,
        paused_because: Some("It failed 3 times in a row".to_owned()),
        last_run: Some(run(
            33,
            3,
            RunState::Failed,
            50 * HOUR,
            "The agent could not finish its turn",
        )),
        ..schedule(
            3,
            "Dependency check",
            "Update the dependencies and run the tests.",
            When::Week {
                days: vec![Weekday::Monday, Weekday::Thursday],
                hour: 17,
                minute: 30,
            },
            new_workspace(false),
            "conductor",
        )
    };
    let mut schedules = vec![inbox, morning, dependencies];
    for schedule in schedules.iter_mut().filter(|schedule| !schedule.paused) {
        schedule.next_at = schedule.spec.when.next_after(ui::now(), &ui::Here);
    }
    Schedules {
        schedules,
        all_paused_since: None,
    }
}

/// A daemon that keeps `list`, pauses and deletes as the real one does.
fn daemon(list: Schedules) -> FakeDaemon {
    let daemon = host_setup::tests::daemon();
    let kept = Arc::new(Mutex::new(list));
    daemon.respond(move |request| {
        let mut kept = kept.lock().unwrap();
        match request {
            ArchcarRequest::ListSchedules => {}
            ArchcarRequest::SetSchedulePaused {
                schedule_id: None,
                paused,
            } => {
                kept.all_paused_since = paused.then(|| ui::now() - 60);
                for schedule in &mut kept.schedules {
                    schedule.next_at = (!paused && !schedule.paused).then(|| ui::now() + HOUR);
                }
            }
            ArchcarRequest::SetSchedulePaused {
                schedule_id: Some(id),
                paused,
            } => {
                for schedule in kept.schedules.iter_mut().filter(|one| one.id == *id) {
                    schedule.paused = *paused;
                    schedule.paused_because = None;
                    schedule.next_at = (!paused).then(|| ui::now() + HOUR);
                }
            }
            ArchcarRequest::DeleteSchedule { schedule_id } => {
                kept.schedules.retain(|one| one.id != *schedule_id);
            }
            ArchcarRequest::RunScheduleNow { schedule_id } => {
                let schedule = kept.schedules.iter_mut().find(|one| one.id == *schedule_id)?;
                schedule.last_run = Some(ScheduleRun {
                    by_hand: true,
                    started_at: None,
                    ..run(90, *schedule_id, RunState::Waiting, 0, "About to start")
                });
                return Some(ArchcarResponse::Schedule {
                    schedule: schedule.clone(),
                });
            }
            ArchcarRequest::GetScheduleRuns { schedule_id, .. } => {
                let schedule = kept.schedules.iter().find(|one| one.id == *schedule_id)?;
                let mut runs: Vec<ScheduleRun> = schedule.last_run.iter().cloned().collect();
                runs.push(run(
                    2,
                    *schedule_id,
                    RunState::Missed,
                    90 * HOUR,
                    "This computer slept or was off for more than 12 hours",
                ));
                return Some(ArchcarResponse::ScheduleRuns {
                    schedule_id: *schedule_id,
                    runs,
                });
            }
            _ => return None,
        }
        Some(ArchcarResponse::Schedules {
            schedules: kept.clone(),
        })
    });
    daemon
}

fn open(list: Schedules, dark: bool) -> Harness {
    let builder = Harness::builder()
        .daemon(daemon(list))
        .size(1100.0, 1150.0)
        .route(Route::Schedules);
    let mut app = if dark { builder } else { builder.light() }.start();
    app.settle();
    app
}

fn asked(app: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    app.daemon.requests().iter().filter(|one| wanted(one)).count()
}

fn spoken(app: &Harness, key: &str) -> String {
    let tree = app.tree();
    let node = tree.find(key).unwrap_or_else(|| panic!("no {key}"));
    node.name.clone().unwrap_or_default()
}

#[test]
fn says_what_runs_next_and_when_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut app = open(list(), dark);
        let shown = app.state().screens.schedules.list.value().unwrap().clone();
        let times = shown.schedules.iter().filter_map(|one| Some((one.next_at?, &one.spec.name)));
        let (at, first) = times.min().unwrap();
        let morning = shown.schedules[1].next_at.unwrap();
        for text in [
            "Monday to Friday at 9:00 AM",
            "Every hour, 15 minutes past",
            "Every Mon, Thu at 5:30 PM",
            "Claude gets the prompt in a new workspace of conductor, and what it changes becomes a \
             draft pull request.",
            "The prompt goes to the chat Support inbox in sidebar-polish.",
            "Paused itself. It failed 3 times in a row.",
            &copy::next_up(first, &ui::moment(at)),
            &copy::runs(&ui::moment(morning)),
            &copy::rules(),
        ] {
            assert!(app.has_text(text), "{text:?} is missing: {:?}", app.texts());
        }
        assert!(spoken(&app, "schedule-2-last").starts_with("Running. "));
        app.click("schedule-1-history");
        app.snapshot(&format!("schedules-{mode}"));
        app.dump_tree("schedules");
        app.assert_accessible();
    }
}

#[test]
fn one_click_pauses_everything_and_one_resumes_it() {
    let mut app = open(list(), true);
    app.click("schedules-pause-all");
    app.settle();
    assert!(app.has("schedules-all-paused") && !app.has("schedules-next"));
    assert!(app.has_text(copy::HELD_BACK) && app.has_text(copy::RESUME_ALL));
    assert_eq!(
        asked(&app, |request| *request
            == ArchcarRequest::SetSchedulePaused {
                schedule_id: None,
                paused: true
            }),
        1
    );
    app.snapshot("schedules-paused");
    app.click("schedules-pause-all");
    app.settle();
    assert!(!app.has("schedules-all-paused") && app.has("schedules-next"));
}

#[test]
fn a_card_pauses_runs_and_deletes_its_own_schedule() {
    let mut app = open(list(), true);
    app.click("schedule-1-pause");
    app.settle();
    assert!(app.has_text(copy::PAUSED_LINE));
    app.click("schedule-1-run");
    app.settle();
    assert!(spoken(&app, "schedule-1-last").starts_with("Waiting. "));
    assert!(spoken(&app, "schedule-1-last").contains("started by you"));
    // It has a run at work now, so another click asks for nothing.
    app.click("schedule-1-run");
    let runs = |app: &Harness| {
        asked(app, |request| {
            matches!(request, ArchcarRequest::RunScheduleNow { schedule_id: 1 })
        })
    };
    assert_eq!(runs(&app), 1);

    app.click("schedule-1-more-button");
    app.click("schedule-1-more-delete");
    assert!(app.has_text(copy::DELETE_DETAIL), "it asks first");
    assert!(app.has("schedule-1"));
    app.click("prompt-confirm");
    app.settle();
    assert!(!app.has("schedule-1") && app.has("schedule-2"));
}

#[test]
fn a_refusal_is_said_and_the_button_works_again() {
    let mut app = open(list(), true);
    app.daemon.respond(|request| {
        matches!(request, ArchcarRequest::RunScheduleNow { .. }).then(|| ArchcarResponse::Error {
            message: "This schedule already has a run at work".to_owned(),
        })
    });
    app.click("schedule-1-run");
    app.settle();
    assert!(app.has_text(copy::RUN_FAILED));
    assert!(app.has_text("This schedule already has a run at work"));
    assert!(app.state().screens.schedules.busy.is_empty());
}

#[test]
fn a_run_opens_its_chat() {
    let mut app = open(list(), true);
    assert!(!app.has("schedule-3-last-open"), "it has no chat");
    app.click("schedule-1-last-open");
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    assert_eq!(*app.state().nav.current(), Route::Workspace { name });
    let daemon = app.state().daemon.identity();
    let last = &app.state().prefs.view(&daemon).last_chats;
    assert_eq!(last.get(&WorkspaceId(1)), Some(&ChatId(7)));
}

#[test]
fn the_history_follows_the_daemon_while_it_is_open() {
    let mut app = open(list(), true);
    let reads = |app: &Harness| {
        asked(app, |request| {
            matches!(request, ArchcarRequest::GetScheduleRuns { schedule_id: 1, .. })
        })
    };
    app.click("schedule-1-history");
    app.settle();
    assert!(!app.has("schedule-run-11") && app.has("schedule-run-2"));
    assert_eq!(reads(&app), 1);
    app.emit(ArchcarEvent::SchedulesChanged {});
    app.settle();
    assert_eq!(reads(&app), 2);
    app.click("schedule-1-history");
    assert!(!app.has("schedule-run-2"));
    app.emit(ArchcarEvent::SchedulesChanged {});
    app.settle();
    assert_eq!(reads(&app), 2, "nobody looks at it");
}

#[test]
fn an_empty_page_says_what_a_schedule_is_for() {
    let mut app = open(Schedules::default(), true);
    assert!(app.has("schedules-empty") && !app.has("schedules-pause-all"));
    app.click("schedules-new");
    assert_eq!(
        dialogs::on_show(app.state()),
        Some(Dialog::Schedule { schedule: None })
    );
}

#[test]
fn a_list_that_cannot_be_read_can_be_tried_again() {
    let daemon = daemon(list());
    daemon.respond(|request| {
        matches!(request, ArchcarRequest::ListSchedules).then(|| ArchcarResponse::Error {
            message: "database is locked".to_owned(),
        })
    });
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(Route::Schedules)
        .start();
    app.settle();
    assert!(app.has("schedules-error") && !app.has("schedules-reading"));
    app.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ListSchedules).then(|| ArchcarResponse::Schedules {
            schedules: list(),
        })
    });
    app.click("schedules-retry");
    app.settle();
    assert!(!app.has("schedules-error") && app.has("schedule-1"));
}
