//! Reading what the Checks panel lists beyond the summary: the readiness
//! report, the workflow runs and the configured checks.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::state::{Loaded, Panel};
use super::update::{entry_mut, state};
use crate::daemon::DaemonError;
use crate::domain::pull_request::Readiness;
use crate::expect_response;
use crate::state::AppState;

/// Read what the Checks panel lists. Each list keeps what it had until its
/// answer arrives.
pub(super) fn load(app: &mut AppState, workspace: &str) {
    let has_pull_request = app
        .inventory
        .workspace(workspace)
        .is_some_and(|facts| facts.pull_request.is_some());
    let panel = &mut state(app).ensure(workspace).panel;
    panel.runs.start();
    panel.configured.start();
    let name = workspace.to_owned();
    app.daemon.request(
        ArchcarRequest::ListWorkflowRuns {
            workspace: name.clone(),
        },
        move |app, response| {
            let runs = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::WorkflowRuns { summary, .. } => summary)
            });
            if let Some(shown) = panel_answer(app, &name, &runs) {
                shown.runs.finish(runs.map_err(|error| error.to_string()));
            }
        },
    );
    let name = workspace.to_owned();
    app.daemon.request(
        ArchcarRequest::ListWorkspaceChecks {
            workspace: name.clone(),
        },
        move |app, response| {
            let checks = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::WorkspaceChecks { checks, .. } => checks)
            });
            if let Some(shown) = panel_answer(app, &name, &checks) {
                shown
                    .configured
                    .finish(checks.map_err(|error| error.to_string()));
            }
        },
    );
    // GitHub has nothing to say about a pull request that does not exist,
    // and the daemon would only refuse.
    if !has_pull_request {
        if let Some(entry) = entry_mut(app, workspace) {
            entry.panel.readiness = Loaded::default();
        }
        return;
    }
    if let Some(entry) = entry_mut(app, workspace) {
        entry.panel.readiness.start();
    }
    let name = workspace.to_owned();
    app.daemon.request(
        ArchcarRequest::GetPullRequestReadiness {
            workspace: name.clone(),
        },
        move |app, response| {
            let readiness = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::PullRequestReadiness { text, .. } => text)
            });
            if let Some(shown) = panel_answer(app, &name, &readiness) {
                shown.readiness.finish(
                    readiness
                        .map(|report| Readiness::parse(&report))
                        .map_err(|error| error.to_string()),
                );
            }
        },
    );
}

/// The panel an answer belongs to. `None` when the answer is from a machine
/// the app has left, which is not a failure to show.
fn panel_answer<'a, T>(
    app: &'a mut AppState,
    workspace: &str,
    outcome: &Result<T, DaemonError>,
) -> Option<&'a mut Panel> {
    if matches!(outcome, Err(DaemonError::Superseded)) {
        return None;
    }
    entry_mut(app, workspace).map(|entry| &mut entry.panel)
}
