//! Every change to the Dashboard's own state.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::background_tasks::BackgroundTask;
use rune::Tx;

use crate::daemon::DaemonError;
use crate::domain::BackgroundTaskFacts;
use crate::expect_response;
use crate::screens::dialogs::{self, Dialog};
use crate::state::{AppState, Load, Route};
use crate::strings::dashboard as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;

/// How often the strip re-reads while a task is under way, in seconds. The
/// daemon announces each step a task takes, but not a cancel made from
/// another window or the command line; this catches those.
pub const TASK_REFRESH_SECONDS: f64 = 5.0;

#[derive(Debug, Clone)]
pub enum Msg {
    /// Show one repository's workspaces, or all of them.
    ShowRepository(Option<String>),
    /// Read the background tasks.
    LoadTasks,
    TasksLoaded(Result<Vec<BackgroundTask>, DaemonError>),
    /// The daemon announced that a task moved on.
    TaskChanged(Box<BackgroundTask>),
    /// Ask before cancelling a task. `opener` is the key of the button
    /// pressed, which gets focus back.
    AskCancel { task: i64, opener: String },
    Cancel(i64),
    Cancelled(i64, Result<Box<BackgroundTask>, DaemonError>),
    /// Open a repository or workspace dialog. `opener` is the key of the
    /// button pressed, which gets focus back.
    Open {
        dialog: Dialog,
        opener: &'static str,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::ShowRepository(repository) => app.screens.dashboard.repository = repository,
        Msg::LoadTasks => load_tasks(app),
        Msg::TasksLoaded(Ok(_)) if announced_since_read(app) => {
            // A task moved on while this read was in flight, so the read may
            // be older than what is shown. Ask again and keep what is shown.
            load_tasks(app);
        }
        Msg::TasksLoaded(Ok(tasks)) => {
            let state = &mut app.screens.dashboard;
            state.tasks = tasks.iter().map(BackgroundTaskFacts::from_record).collect();
            state.tasks_load = Load::Ready;
        }
        // The app moved to another machine first; its tasks are being read.
        Msg::TasksLoaded(Err(DaemonError::Superseded))
        | Msg::Cancelled(_, Err(DaemonError::Superseded)) => {}
        Msg::TasksLoaded(Err(error)) => {
            app.screens.dashboard.tasks_load = Load::Failed(error.to_string());
        }
        Msg::TaskChanged(task) => {
            app.screens.dashboard.announced += 1;
            keep(app, &task);
        }
        Msg::AskCancel { task, opener } => ask_cancel(app, task, &opener),
        Msg::Cancel(task) => cancel(app, task),
        Msg::Cancelled(task, Ok(record)) => {
            app.screens.dashboard.cancelling.remove(&task);
            keep(app, &record);
        }
        Msg::Cancelled(task, Err(error)) => {
            app.screens.dashboard.cancelling.remove(&task);
            overlay::toast(
                app,
                Toast::error(copy::CANCEL_FAILED).detail(&error.to_string()),
            );
            // It may have finished on its own meanwhile: show where it stands.
            load_tasks(app);
        }
        Msg::Open { dialog, opener } => dialogs::open(app, dialog, Some(opener)),
    }
}

fn announced_since_read(app: &AppState) -> bool {
    let state = &app.screens.dashboard;
    state.announced != state.read_began_at
}

fn load_tasks(app: &mut AppState) {
    let state = &mut app.screens.dashboard;
    state.asked = true;
    state.read_began_at = state.announced;
    app.daemon.clone().request(
        ArchcarRequest::ListBackgroundTasks { active_only: false },
        |app, response| {
            let tasks = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::BackgroundTasks { tasks } => tasks)
            });
            update(app, Msg::TasksLoaded(tasks));
        },
    );
}

/// Record where one task stands: replace what was known, or add it.
fn keep(app: &mut AppState, record: &BackgroundTask) {
    let facts = BackgroundTaskFacts::from_record(record);
    let tasks = &mut app.screens.dashboard.tasks;
    match tasks.iter_mut().find(|task| task.id == facts.id) {
        Some(known) => *known = facts,
        None => tasks.push(facts),
    }
}

fn ask_cancel(app: &mut AppState, task: i64, opener: &str) {
    let Some(title) = app
        .screens
        .dashboard
        .tasks
        .iter()
        .find(|known| known.id == task)
        .map(|known| known.title.clone())
    else {
        return;
    };
    let prompt = Prompt::confirm(
        &copy::cancel_title(&title),
        copy::CANCEL_DETAIL,
        copy::CANCEL_CONFIRM,
        move |app| update(app, Msg::Cancel(task)),
    )
    .destructive()
    .dismiss_label(copy::KEEP_RUNNING)
    .opener(opener);
    overlay::ask(app, prompt);
}

fn cancel(app: &mut AppState, task: i64) {
    if !app.screens.dashboard.cancelling.insert(task) {
        return;
    }
    app.daemon.clone().request(
        ArchcarRequest::CancelBackgroundTask {
            background_task_id: task,
        },
        move |app, response| {
            let record = response.and_then(|response| {
                expect_response!(
                    response,
                    ArchcarResponse::BackgroundTaskSaved { task } => Box::new(task)
                )
            });
            update(app, Msg::Cancelled(task, record));
        },
    );
}

/// The wake-up that brings the next read round. The number is "WP21" in
/// ASCII, so it cannot collide with another screen's key.
const TASK_WAKE: rune::WakeKey = rune::WakeKey::new(0x5750_3231);

/// This screen's turn at the start of a frame. It reads the tasks the first time
/// the Dashboard shows (the app opens on it, so nothing "enters" it), then
/// re-reads every [`TASK_REFRESH_SECONDS`] while the Dashboard is showing a
/// task that is still under way. Returns whether anything a person can see
/// changed.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let showing = matches!(app.nav.current(), Route::Dashboard);
    let state = &mut app.screens.dashboard;
    if showing && !state.asked {
        load_tasks(app);
        return false;
    }
    if !showing || !state.tasks.iter().any(|task| task.status.is_active()) {
        state.next_read = None;
        return false;
    }
    let due = state.next_read.is_some_and(|due| clock >= due);
    if state.next_read.is_none() || due {
        let next = clock + TASK_REFRESH_SECONDS;
        state.next_read = Some(next);
        tx.wake_at_key(TASK_WAKE, next);
    }
    if due {
        load_tasks(app);
    }
    due
}
