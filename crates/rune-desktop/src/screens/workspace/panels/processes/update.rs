use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::super::read;
use super::{Job, State};
use crate::daemon::DaemonError;
use crate::domain::processes::ProcessList;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::processes as copy;
use crate::ui::AsyncAction;

#[derive(Debug, Clone)]
pub enum Msg {
    Load,
    RefreshLog,
    Run,
    Ran(Result<(), DaemonError>),
    Stop,
    Stopped(Result<(), DaemonError>),
    /// Turn spotlight on or off.
    Spotlight(bool),
    SpotlightChanged(Result<bool, DaemonError>),
    CleanUp,
    /// How many stale records were put right.
    CleanedUp(Result<usize, DaemonError>),
}

fn state_mut<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut State> {
    let panels = app.screens.workspace.panels.of_mut(workspace)?;
    Some(&mut panels.processes)
}

pub fn update(app: &mut AppState, workspace: &str, msg: Msg) {
    let name = || workspace.to_owned();
    match msg {
        Msg::Load => {
            read_runs(app, workspace);
            read(
                app,
                workspace,
                ArchcarRequest::GetSpotlightStatus { workspace: name() },
                |panels| &mut panels.processes.spotlight,
                |response| expect_response!(response, ArchcarResponse::SpotlightStatus { active, .. } => active),
            );
            read(
                app,
                workspace,
                ArchcarRequest::GetWorkspaceRunScripts { workspace: name() },
                |panels| &mut panels.processes.scripts,
                |response| expect_response!(response, ArchcarResponse::WorkspaceRunScripts { scripts, .. } => scripts),
            );
        }
        Msg::RefreshLog => read_log(app, workspace),
        Msg::Run => act(
            app,
            workspace,
            Job::Run,
            ArchcarRequest::RunWorkspaceScript { workspace: name() },
            |response| {
                Msg::Ran(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::RunScriptStarted { .. } => ())
                }))
            },
        ),
        Msg::Ran(result) => finish(
            app,
            workspace,
            result.map(|()| copy::RUN_STARTED.to_owned()),
            copy::not_started,
        ),
        Msg::Stop => act(
            app,
            workspace,
            Job::Stop,
            ArchcarRequest::StopWorkspaceScript { workspace: name() },
            |response| {
                Msg::Stopped(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::RunScriptStopped { .. } => ())
                }))
            },
        ),
        Msg::Stopped(result) => finish(
            app,
            workspace,
            result.map(|()| copy::RUN_STOPPED.to_owned()),
            copy::not_stopped,
        ),
        Msg::Spotlight(on) => {
            let request = if on {
                ArchcarRequest::StartSpotlight { workspace: name() }
            } else {
                ArchcarRequest::StopSpotlight { workspace: name() }
            };
            act(app, workspace, Job::Spotlight, request, |response| {
                Msg::SpotlightChanged(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::SpotlightStatus { active, .. } => active)
                }))
            });
        }
        Msg::SpotlightChanged(result) => {
            if let (Ok(active), Some(state)) = (&result, state_mut(app, workspace)) {
                state.spotlight.settle(Ok(*active));
            }
            let done = result.map(|active| {
                if active {
                    copy::SPOTLIGHT_STARTED.to_owned()
                } else {
                    copy::SPOTLIGHT_STOPPED.to_owned()
                }
            });
            finish(app, workspace, done, copy::spotlight_failed);
        }
        // Not about this workspace alone: the daemon checks every one.
        Msg::CleanUp => act(
            app,
            workspace,
            Job::CleanUp,
            ArchcarRequest::RecoverWorkspaceLifecycleJobs,
            |response| {
                Msg::CleanedUp(response.and_then(|response| {
                    expect_response!(
                        response,
                        ArchcarResponse::WorkspaceLifecycleRecovery { recovered, reconciled_processes } => {
                            recovered + reconciled_processes
                        }
                    )
                }))
            },
        ),
        Msg::CleanedUp(result) => {
            let done = result.map(|records| {
                if records == 0 {
                    copy::NOTHING_STALE.to_owned()
                } else {
                    copy::cleaned_up(records)
                }
            });
            finish(app, workspace, done, copy::not_cleaned_up);
        }
    }
}

/// The process list and the run output: what an action here can change.
fn read_runs(app: &mut AppState, workspace: &str) {
    read(
        app,
        workspace,
        ArchcarRequest::GetWorkspaceProcesses {
            workspace: workspace.to_owned(),
        },
        |panels| &mut panels.processes.processes,
        |response| {
            expect_response!(response, ArchcarResponse::WorkspaceProcesses { text, .. } => {
                ProcessList::parse(&text)
            })
        },
    );
    read_log(app, workspace);
}

fn read_log(app: &mut AppState, workspace: &str) {
    read(
        app,
        workspace,
        ArchcarRequest::GetRunLog {
            workspace: workspace.to_owned(),
        },
        |panels| &mut panels.processes.log,
        |response| expect_response!(response, ArchcarResponse::RunLog { log, .. } => log),
    );
}

fn act(
    app: &mut AppState,
    workspace: &str,
    job: Job,
    request: ArchcarRequest,
    answer: fn(Result<ArchcarResponse, DaemonError>) -> Msg,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    if state.action.is_busy() {
        return;
    }
    state.action = AsyncAction::Busy;
    state.job = job;
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        update(app, &workspace, answer(response));
    });
}

fn finish(
    app: &mut AppState,
    workspace: &str,
    result: Result<String, DaemonError>,
    failed: fn(&str) -> String,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    state.action = match result {
        Ok(message) => AsyncAction::Done(message),
        Err(DaemonError::Superseded) => AsyncAction::Idle,
        Err(error) => AsyncAction::Failed(failed(&error.to_string())),
    };
    read_runs(app, workspace);
}
