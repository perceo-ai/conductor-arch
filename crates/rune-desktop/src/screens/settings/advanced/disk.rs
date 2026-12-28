//! What conversations and logs take up on the machine agents run on, and
//! the button that frees some of it. The background service does the work
//! and does not announce its progress, so it is asked again while it is at
//! it and this section shows.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::disk_care::{DiskCareActivity, DiskCareStatus};
use rune::{El, Tx};

use super::Msg;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::screens::settings::{Loaded, Msg as Settings, Section, send};
use crate::state::{AppState, Route};
use crate::strings::settings as page;
use crate::strings::settings::advanced as copy;
use crate::ui::prompt::Prompt;
use crate::ui::{AsyncAction, AsyncRow, Ui, overlay};

pub const ROW: &str = "disk";
const BUTTON: &str = "disk-button";

/// Seconds between two looks while the service is at work.
const LOOK_EVERY: f64 = 2.0;
const WAKE: rune::WakeKey = rune::WakeKey::new(0x5750_3338);

#[derive(Default)]
pub struct State {
    status: Loaded<DiskCareStatus>,
    /// The person pressed the button here, so the outcome is theirs to hear.
    asked: bool,
    /// Why the button's request failed.
    refused: Option<String>,
    /// A request is waiting for its answer.
    in_flight: bool,
    /// When to look again, once a look came back.
    due: Option<f64>,
}

fn own(app: &mut AppState) -> &mut State {
    &mut app.screens.settings.advanced.disk
}

fn ask(app: &mut AppState, request: ArchcarRequest) {
    if own(app).in_flight {
        return;
    }
    let pressed = matches!(request, ArchcarRequest::FreeUpDisk);
    own(app).in_flight = true;
    app.daemon.clone().request(request, move |app, outcome| {
        let state = own(app);
        state.in_flight = false;
        state.due = None;
        let status = outcome.and_then(|response| {
            expect_response!(response, ArchcarResponse::DiskCareStatus { status } => status)
        });
        match status {
            Ok(status) => state.status = Loaded::Ready(status),
            Err(DaemonError::Superseded) => {}
            Err(error) if pressed => {
                state.asked = false;
                state.refused = Some(page::because(copy::DISK_FAILED, &error.to_string()));
            }
            // A service from before this answers with every request it
            // knows, which tells a person nothing.
            Err(_) => state.status = Loaded::Failed(copy::DISK_UNREAD.to_owned()),
        }
    });
}

pub fn load(app: &mut AppState) {
    ask(app, ArchcarRequest::GetDiskCare);
}

/// The button: find out what would go, say it, and go ahead only on a yes.
pub fn ask_first(app: &mut AppState) {
    let state = own(app);
    if state.in_flight {
        return;
    }
    state.in_flight = true;
    state.refused = None;
    let request = ArchcarRequest::PlanFreeUpDisk;
    app.daemon.clone().request(request, |app, outcome| {
        own(app).in_flight = false;
        let plan = outcome.and_then(|response| {
            expect_response!(response, ArchcarResponse::DiskCarePlan { plan } => plan)
        });
        match plan {
            Ok(plan) => {
                let detail = copy::disk_plan(&plan);
                let prompt =
                    Prompt::confirm(copy::DISK_ASK, &detail, copy::DISK_FREE_UP, free_up)
                        .destructive()
                        .opener(BUTTON);
                overlay::ask(app, prompt);
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                own(app).refused = Some(page::because(copy::DISK_FAILED, &error.to_string()));
            }
        }
    });
}

fn free_up(app: &mut AppState) {
    let state = own(app);
    state.asked = true;
    state.refused = None;
    ask(app, ArchcarRequest::FreeUpDisk);
}

/// Look again while the service is at work and the row is on screen.
pub fn tick(app: &mut AppState, now: f64, tx: &mut Tx) {
    let shown = matches!(app.nav.current(), Route::Settings)
        && app.screens.settings.section == Section::Advanced;
    let state = own(app);
    let working = matches!(
        &state.status,
        Loaded::Ready(status) if status.activity != DiskCareActivity::Idle
    );
    if !shown || !working || state.in_flight {
        return;
    }
    let due = *state.due.get_or_insert(now + LOOK_EVERY);
    if due <= now {
        load(app);
    } else {
        tx.wake_at_key(WAKE, due);
    }
}

/// Where the button's work stands.
fn action(state: &State, status: &DiskCareStatus) -> AsyncAction {
    if let Some(reason) = &state.refused {
        return AsyncAction::Failed(reason.clone());
    }
    if status.activity != DiskCareActivity::Idle {
        return AsyncAction::Busy;
    }
    match &status.last {
        Some(last) if state.asked => match &last.problem {
            Some(problem) => AsyncAction::Failed(page::because(copy::DISK_FAILED, problem)),
            None => AsyncAction::Done(copy::disk_freed(last.freed_bytes)),
        },
        _ => AsyncAction::Idle,
    }
}

const fn busy_label(activity: DiskCareActivity) -> &'static str {
    match activity {
        DiskCareActivity::WaitingForAgents => copy::DISK_WAITING,
        DiskCareActivity::Compacting => copy::DISK_COMPACTING,
        DiskCareActivity::Idle | DiskCareActivity::Cleaning => copy::DISK_CLEANING,
    }
}

pub fn view(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.settings.advanced.disk;
    match &state.status {
        Loaded::Ready(status) => {
            let detail = copy::disk_detail(status.database_bytes, status.log_bytes);
            AsyncRow::new(ROW, copy::DISK, copy::DISK_FREE_UP, busy_label(status.activity))
                .detail(&detail)
                .build(
                    ui,
                    &action(state, status),
                    send(Settings::Advanced(Msg::FreeUpDisk)),
                )
        }
        Loaded::Loading => AsyncRow::new(ROW, copy::DISK, copy::DISK_FREE_UP, page::LOADING)
            .build(ui, &AsyncAction::Busy, |_| {}),
        Loaded::Failed(reason) => AsyncRow::new(ROW, copy::DISK, page::RETRY, page::LOADING).build(
            ui,
            &AsyncAction::Failed(reason.clone()),
            send(Settings::Advanced(Msg::ReadDisk)),
        ),
    }
}
