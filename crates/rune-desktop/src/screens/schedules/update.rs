//! Every change to the Schedules page's state.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::schedules::{ScheduleRun, Schedules};

use crate::daemon::DaemonError;
use crate::domain::{ChatId, WorkspaceId};
use crate::expect_response;
use crate::screens::dialogs::{self, Dialog};
use crate::state::{AppState, Route};
use crate::strings::schedules as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::update as shell;

/// How much of a schedule's history the page shows.
const RUNS_SHOWN: usize = 20;

#[derive(Debug, Clone)]
pub enum Msg {
    /// The page was opened, or what it shows may be behind.
    Read,
    Loaded(Result<Schedules, DaemonError>),
    ToggleHistory(i64),
    HistoryLoaded(i64, Result<Vec<ScheduleRun>, DaemonError>),
    /// Pause or resume one schedule, or everything.
    Pause {
        schedule: Option<i64>,
        paused: bool,
    },
    RunNow(i64),
    /// Open the dialog on a schedule, or on a new one.
    Edit {
        schedule: Option<i64>,
        opener: String,
    },
    AskDelete {
        schedule: i64,
        opener: String,
    },
    Delete(i64),
    /// The daemon did what was asked about a schedule, or did not. The words
    /// are the title of the error.
    Answered(Option<i64>, &'static str, Result<(), DaemonError>),
    /// Show the chat of a run.
    Open {
        workspace: String,
        id: WorkspaceId,
        chat: ChatId,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Read => {
            read(app);
            let open: Vec<i64> = app.screens.schedules.histories.keys().copied().collect();
            for id in open {
                read_history(app, id);
            }
        }
        Msg::Loaded(outcome) => loaded(app, outcome),
        Msg::ToggleHistory(id) => {
            if app.screens.schedules.histories.remove(&id).is_none() {
                read_history(app, id);
            }
        }
        Msg::HistoryLoaded(id, outcome) => {
            // Closed again, or its schedule is gone.
            let Some(runs) = app.screens.schedules.histories.get_mut(&id) else {
                return;
            };
            if runs.finish(outcome) {
                read_history(app, id);
            }
        }
        Msg::Pause { schedule, paused } => {
            let failed = if paused {
                copy::PAUSE_FAILED
            } else {
                copy::RESUME_FAILED
            };
            let request = ArchcarRequest::SetSchedulePaused {
                schedule_id: schedule,
                paused,
            };
            ask(app, schedule, failed, request);
        }
        Msg::RunNow(id) => ask(
            app,
            Some(id),
            copy::RUN_FAILED,
            ArchcarRequest::RunScheduleNow { schedule_id: id },
        ),
        Msg::Edit { schedule, opener } => {
            let schedule = match schedule {
                Some(id) => match app.screens.schedules.schedule(id) {
                    Some(schedule) => Some(Box::new(schedule.clone())),
                    None => return,
                },
                None => None,
            };
            dialogs::open(app, Dialog::Schedule { schedule }, Some(&opener));
        }
        Msg::AskDelete { schedule, opener } => ask_delete(app, schedule, &opener),
        Msg::Delete(id) => ask(
            app,
            Some(id),
            copy::DELETE_FAILED,
            ArchcarRequest::DeleteSchedule { schedule_id: id },
        ),
        Msg::Answered(schedule, failed, outcome) => {
            app.screens.schedules.busy.remove(&schedule);
            match outcome {
                Ok(()) => update(app, Msg::Read),
                Err(DaemonError::Superseded) => {}
                Err(error) => {
                    overlay::toast(app, Toast::error(failed).detail(&error.to_string()));
                }
            }
        }
        Msg::Open {
            workspace,
            id,
            chat,
        } => {
            // The workspace screen reads its chats once it shows, and opens
            // the one it showed last.
            let daemon = app.daemon.identity();
            app.prefs.view_mut(&daemon).last_chats.insert(id, chat);
            shell::save_prefs(app);
            shell::update(app, shell::Msg::Navigate(Route::Workspace { name: workspace }));
        }
    }
}

fn read(app: &mut AppState) {
    if !app.screens.schedules.list.begin() {
        return;
    }
    app.daemon
        .request(ArchcarRequest::ListSchedules, |app, response| {
            let outcome = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::Schedules { schedules } => schedules)
            });
            update(app, Msg::Loaded(outcome));
        });
}

fn loaded(app: &mut AppState, outcome: Result<Schedules, DaemonError>) {
    let state = &mut app.screens.schedules;
    let owed = state.list.finish(outcome);
    if let Some(list) = state.list.value() {
        state
            .histories
            .retain(|id, _| list.schedules.iter().any(|schedule| schedule.id == *id));
    }
    if owed {
        read(app);
    }
}

fn read_history(app: &mut AppState, id: i64) {
    let runs = app.screens.schedules.histories.entry(id).or_default();
    if !runs.begin() {
        return;
    }
    let request = ArchcarRequest::GetScheduleRuns {
        schedule_id: id,
        limit: RUNS_SHOWN,
    };
    app.daemon.request(request, move |app, response| {
        let outcome = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ScheduleRuns { runs, .. } => runs)
        });
        update(app, Msg::HistoryLoaded(id, outcome));
    });
}

/// Send `request` about `schedule`, unless one is on its way.
fn ask(app: &mut AppState, schedule: Option<i64>, failed: &'static str, request: ArchcarRequest) {
    if !app.screens.schedules.busy.insert(schedule) {
        return;
    }
    app.daemon.request(request, move |app, response| {
        let outcome = response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::Schedule { .. } | ArchcarResponse::Schedules { .. } => ()
            )
        });
        update(app, Msg::Answered(schedule, failed, outcome));
    });
}

fn ask_delete(app: &mut AppState, id: i64, opener: &str) {
    let Some(schedule) = app.screens.schedules.schedule(id) else {
        return;
    };
    let prompt = Prompt::confirm(
        &copy::delete_title(&schedule.spec.name),
        copy::DELETE_DETAIL,
        copy::DELETE_CONFIRM,
        move |app| update(app, Msg::Delete(id)),
    )
    .destructive()
    .opener(opener);
    overlay::ask(app, prompt);
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}
