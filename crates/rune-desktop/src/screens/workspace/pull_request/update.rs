//! Every change to the pull request state: reading the checks summary,
//! syncing with GitHub, loading the Checks panel, and asking the agent.

use archductor_core::archcar::protocol::{
    ArchcarChecksSummary, ArchcarEvent, ArchcarInputKind, ArchcarRequest, ArchcarResponse,
    WorkspaceGitAction,
};
use rune::Tx;

use super::agent::{self, Queued};
use super::state::{Asking, Entry, State};
use super::{model, seams};
use crate::daemon::DaemonError;
use crate::domain::pull_request::{ChecksSummary, Readiness};
use crate::domain::workspace::PullRequestState;
use crate::expect_response;
use crate::os;
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;

pub enum Msg {
    /// The workspace came on screen: read everything.
    Show(String),
    /// The strip's button was pressed.
    Act(String),
    /// The review button was pressed.
    Review(String),
    /// Read the Checks panel's lists again.
    ReloadPanel(String),
    /// Merge on GitHub now, without the agent. For the shortcut; asks first.
    MergeNow(String),
    /// Push now, without the agent. For the shortcut; asks first.
    PushNow(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(workspace) => {
            read_summary(app, &workspace);
            load_panel(app, &workspace);
        }
        Msg::Act(workspace) => {
            let action = model::strip(app, &workspace).and_then(|strip| strip.action());
            if let Some(action) = action {
                ask(app, workspace, Asking::Strip(action));
            }
        }
        Msg::Review(workspace) => ask(app, workspace, Asking::Review),
        Msg::ReloadPanel(workspace) => load_panel(app, &workspace),
        Msg::MergeNow(workspace) => confirm_merge(app, workspace),
        Msg::PushNow(workspace) => confirm_push(app, workspace),
    }
}

fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.pull_request
}

fn entry_mut<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut Entry> {
    state(app).entry_mut(workspace)
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::WorkspaceGitChanged { workspace } => changed(app, Some(workspace)),
        ArchcarEvent::InventoryChanged { workspace, .. } => changed(app, workspace.as_deref()),
        ArchcarEvent::WorkspaceRenamed { old_name, new_name } => {
            state(app).rename(old_name, new_name);
        }
        _ => {}
    }
}

/// Announcements were missed, so the workspace on screen is read again as
/// if it had been announced.
pub fn on_resync(app: &mut AppState) {
    changed(app, None);
}

/// Something about `workspace` changed, or about every workspace when the
/// daemon did not say which. Only the one on screen is read: the others are
/// read when they come on screen.
fn changed(app: &mut AppState, workspace: Option<&str>) {
    let Some(shown) = seams::shown_workspace(app).map(str::to_owned) else {
        return;
    };
    if workspace.is_none_or(|workspace| workspace == shown) {
        read_summary(app, &shown);
    }
}

/// Read the checks summary. One read at a time per workspace; a change
/// that arrives while one is out is read again when it lands.
pub(super) fn read_summary(app: &mut AppState, workspace: &str) {
    let read = &mut state(app).ensure(workspace).summary_read;
    if read.in_flight {
        read.stale = true;
        return;
    }
    read.in_flight = true;
    let name = workspace.to_owned();
    let request = ArchcarRequest::GetChecksSummary {
        workspace: name.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let summary = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChecksSummary { summary, .. } => summary)
        });
        summary_read(app, &name, summary);
    });
}

fn summary_read(
    app: &mut AppState,
    workspace: &str,
    outcome: Result<ArchcarChecksSummary, DaemonError>,
) {
    let now = state(app).clock;
    let Some(entry) = entry_mut(app, workspace) else {
        return;
    };
    entry.summary_read.in_flight = false;
    entry.summary_read.answered_at = Some(now);
    // A failed read keeps the last answer: stale checks beat no checks.
    if let Ok(summary) = outcome {
        entry.summary = Some(ChecksSummary::from_wire(&summary));
    }
    if std::mem::take(&mut entry.summary_read.stale) {
        read_summary(app, workspace);
    }
}

/// Have the daemon read the pull request from GitHub again. It announces
/// whatever changed, which is what moves the sidebar row too.
pub(super) fn sync_with_github(app: &mut AppState, workspace: &str) {
    let pull_request = app
        .inventory
        .workspace(workspace)
        .and_then(|facts| facts.pull_request)
        .map(|pull_request| pull_request.number);
    let entry = state(app).ensure(workspace);
    if entry.github_sync.in_flight {
        return;
    }
    entry.github_sync.in_flight = true;
    entry.synced_for = Some(pull_request);
    let name = workspace.to_owned();
    let request = ArchcarRequest::RefreshPullRequest {
        workspace: name.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let now = state(app).clock;
        let Some(entry) = entry_mut(app, &name) else {
            return;
        };
        entry.github_sync.in_flight = false;
        entry.github_sync.answered_at = Some(now);
        // No GitHub sign-in, no network: keep showing the last sync.
        if response.is_ok() {
            read_summary(app, &name);
        }
    });
}

/// Read what the Checks panel lists. Each list keeps what it had until its
/// answer arrives.
fn load_panel(app: &mut AppState, workspace: &str) {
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
            entry.panel.readiness = super::state::Loaded::default();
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
) -> Option<&'a mut super::state::Panel> {
    if matches!(outcome, Err(DaemonError::Superseded)) {
        return None;
    }
    entry_mut(app, workspace).map(|entry| &mut entry.panel)
}

/// Put a request to the agent in the workspace's chat.
fn ask(app: &mut AppState, workspace: String, asking: Asking) {
    let Some(facts) = app.inventory.workspace(&workspace) else {
        return;
    };
    let id = facts.id;
    let (prompt, input_kind, new_chat_title) = match asking {
        Asking::Strip(action) => (
            action.prompt(),
            ArchcarInputKind::ControlCommand,
            copy::GIT_CHAT,
        ),
        Asking::Review => (
            WorkspaceGitAction::OpenPr,
            ArchcarInputKind::ReviewPrompt,
            copy::REVIEW_CHAT,
        ),
    };
    let request = agent::Request {
        workspace: workspace.clone(),
        prompt,
        input_kind,
        preferred_chat: seams::selected_chat(app, id),
        new_chat_title: new_chat_title.to_owned(),
        new_chat_agent: seams::new_chat_agent(app),
    };
    let entry = state(app).ensure(&workspace);
    if entry.asking.is_some() {
        return;
    }
    entry.asking = Some(asking);
    app.daemon.run(
        move |transport| agent::ask(transport, &request),
        move |app, outcome| asked(app, &workspace, asking, outcome),
    );
}

fn asked(
    app: &mut AppState,
    workspace: &str,
    asking: Asking,
    outcome: Result<Queued, DaemonError>,
) {
    if let Some(entry) = entry_mut(app, workspace) {
        entry.asking = None;
    }
    match outcome {
        Ok(queued) => {
            if let Some(id) = app.inventory.workspace(workspace).map(|facts| facts.id) {
                seams::select_chat(app, id, queued.chat);
            }
            let said = match asking {
                Asking::Strip(action) => copy::asked(action),
                Asking::Review => copy::ASKED_REVIEW,
            };
            overlay::toast(app, Toast::success(said));
        }
        // The app moved to another machine: there is nobody to tell.
        Err(DaemonError::Superseded) => {}
        Err(error) => overlay::toast(
            app,
            Toast::error(copy::NOT_ASKED).detail(&error.to_string()),
        ),
    }
}

/// Open the workspace's pull request in the browser.
pub fn open_in_browser(app: &mut AppState, tx: &mut Tx, workspace: &str) {
    if let Some(url) = model::pull_request_url(app, workspace).map(str::to_owned) {
        os::open::open_url(app, tx, &url);
    }
}

fn confirm_merge(app: &mut AppState, workspace: String) {
    let open = app
        .inventory
        .workspace(&workspace)
        .and_then(|facts| facts.pull_request)
        .filter(|pull_request| pull_request.state == PullRequestState::Open);
    let Some(pull_request) = open else {
        overlay::toast(app, Toast::warning(copy::direct::NO_PULL_REQUEST));
        return;
    };
    let prompt = Prompt::confirm(
        &copy::direct::merge_title(pull_request.number),
        copy::direct::MERGE_MESSAGE,
        copy::direct::MERGE_CONFIRM,
        move |app| {
            act_directly(
                app,
                ArchcarRequest::MergePullRequest {
                    workspace: workspace.clone(),
                    method: None,
                },
                &workspace,
                (copy::direct::MERGED, copy::direct::NOT_MERGED),
            );
        },
    );
    overlay::ask(app, prompt);
}

fn confirm_push(app: &mut AppState, workspace: String) {
    let Some(branch) = app
        .inventory
        .workspace(&workspace)
        .map(|facts| facts.branch.clone())
    else {
        return;
    };
    let prompt = Prompt::confirm(
        copy::direct::PUSH_TITLE,
        &copy::direct::push_message(&branch),
        copy::direct::PUSH_CONFIRM,
        move |app| {
            act_directly(
                app,
                ArchcarRequest::PushBranch {
                    workspace: workspace.clone(),
                    force: false,
                },
                &workspace,
                (copy::direct::PUSHED, copy::direct::NOT_PUSHED),
            );
        },
    );
    overlay::ask(app, prompt);
}

/// Send a request that changes the branch or the pull request, say how it
/// went, and read the checks again.
fn act_directly(
    app: &mut AppState,
    request: ArchcarRequest,
    workspace: &str,
    (done, failed): (&'static str, &'static str),
) {
    let name = workspace.to_owned();
    app.daemon.request(request, move |app, response| match response {
        Ok(_) => {
            overlay::toast(app, Toast::success(done));
            read_summary(app, &name);
        }
        Err(DaemonError::Superseded) => {}
        Err(error) => overlay::toast(app, Toast::error(failed).detail(&error.to_string())),
    });
}
