//! The next step towards the merge and "Ship it": asked of the service, which
//! does the work, so it goes on with this app closed.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::ship::NextStep;
use archductor_core::ship::run::{ShipRun, StartedBy};

use super::state::Asking;
use super::update::{entry_mut, read_summary, state, sync_with_github};
use super::seams;
use crate::daemon::DaemonError;
use crate::domain::workspace::PullRequestState;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::pull_request::ship as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// Read everything about `workspace`: its latest run and the next step.
pub(super) fn read(app: &mut AppState, workspace: &str) {
    let name = workspace.to_owned();
    let request = ArchcarRequest::GetShipRun {
        workspace: name.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let run = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ShipRun { run, .. } => run)
        });
        let Some(entry) = entry_mut(app, &name) else {
            return;
        };
        match run {
            Ok(run) => {
                entry.ship.run = run;
                entry.ship.ships = true;
            }
            // An older service does not know the question.
            Err(DaemonError::Superseded) => {}
            Err(_) => entry.ship.ships = false,
        }
    });
    read_step(app, workspace);
}

/// Read the next step. It takes a question to GitHub, so it is asked only for
/// an open pull request, and one at a time.
pub(super) fn read_step(app: &mut AppState, workspace: &str) {
    let open = app
        .inventory
        .workspace(workspace)
        .and_then(|facts| facts.pull_request)
        .is_some_and(|pull_request| pull_request.state == PullRequestState::Open);
    let entry = state(app).ensure(workspace);
    if !open {
        entry.ship.step = None;
        return;
    }
    if entry.step_read.in_flight {
        entry.step_read.stale = true;
        return;
    }
    entry.step_read.in_flight = true;
    let name = workspace.to_owned();
    let request = ArchcarRequest::GetNextShipStep {
        workspace: name.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let step = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::NextShipStep { step, .. } => step)
        });
        let Some(entry) = entry_mut(app, &name) else {
            return;
        };
        entry.step_read.in_flight = false;
        // Without an answer the strip falls back to what it knows itself.
        entry.ship.step = step.ok();
        if std::mem::take(&mut entry.step_read.stale) {
            read_step(app, &name);
        }
    });
}

/// The service announced a run.
pub(super) fn changed(app: &mut AppState, run: &ShipRun) {
    let entry = state(app).ensure(&run.workspace);
    entry.ship.ships = true;
    entry.ship.run = Some(run.clone());
    if seams::shown_workspace(app) == Some(run.workspace.as_str()) {
        read_step(app, &run.workspace);
    }
}

/// Take every step up to the merge.
pub(super) fn start(app: &mut AppState, workspace: String, without_review_bot: bool) {
    let request = ArchcarRequest::StartShipping {
        workspace: workspace.clone(),
        thread_id: None,
        without_review_bot,
        started_by: StartedBy::PersonInApp,
    };
    send(app, workspace, Asking::Ship, request, copy::NOT_STARTED);
}

pub(super) fn stop(app: &mut AppState, workspace: String) {
    let request = ArchcarRequest::StopShipping {
        workspace: workspace.clone(),
    };
    send(app, workspace, Asking::Ship, request, copy::NOT_STOPPED);
}

/// Have the service do the one step the button shows.
pub(super) fn take(app: &mut AppState, workspace: String, step: NextStep) {
    let request = ArchcarRequest::TakeShipStep {
        workspace: workspace.clone(),
        step,
    };
    send(app, workspace, Asking::Step, request, copy::NOT_DONE);
}

fn send(
    app: &mut AppState,
    workspace: String,
    asking: Asking,
    request: ArchcarRequest,
    failed: &'static str,
) {
    let entry = state(app).ensure(&workspace);
    if entry.asking.is_some() {
        return;
    }
    entry.asking = Some(asking);
    app.daemon.request(request, move |app, response| {
        if let Some(entry) = entry_mut(app, &workspace) {
            entry.asking = None;
        }
        match response {
            Ok(ArchcarResponse::ShipRun { run, .. }) => {
                if let Some(entry) = entry_mut(app, &workspace) {
                    entry.ship.run = run;
                }
            }
            Ok(ArchcarResponse::NextShipStep { step, .. }) => {
                if let Some(entry) = entry_mut(app, &workspace) {
                    entry.ship.step = Some(step);
                }
                read_summary(app, &workspace);
                sync_with_github(app, &workspace);
            }
            Err(DaemonError::Superseded) => {}
            Ok(ArchcarResponse::Error { message }) => {
                refused(app, &workspace, failed, &message);
            }
            Ok(_) => refused(app, &workspace, failed, &DaemonError::UnexpectedResponse.to_string()),
            Err(error) => refused(app, &workspace, failed, &error.to_string()),
        }
    });
}

/// Say why, and look again: something else may be to do by now.
fn refused(app: &mut AppState, workspace: &str, what: &str, why: &str) {
    overlay::toast(app, Toast::error(what).detail(why));
    read_step(app, workspace);
}
