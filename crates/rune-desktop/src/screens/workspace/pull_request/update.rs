//! Every change to the pull request state: reading the checks summary,
//! syncing with GitHub, loading the Checks panel, and asking the agent.

use archductor_core::archcar::protocol::{
    ArchcarChecksSummary, ArchcarEvent, ArchcarInputKind, ArchcarRequest, ArchcarResponse,
    WorkspaceGitAction,
};
use archductor_core::check_failure::ActionsJob;
use rune::Tx;

use super::agent::{self, Queued};
use super::state::{Asking, Entry, State};
use super::{failure, model, next_branch, panel, seams, ship};
use crate::daemon::DaemonError;
use crate::domain::pull_request::{ChecksSummary, NextButton};
use crate::expect_response;
use crate::os;
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

pub enum Msg {
    /// The workspace came on screen: read everything.
    Show(String),
    /// The strip's button was pressed.
    Act(String),
    /// Take every step up to the merge.
    Ship(String),
    /// Go on in this workspace on a new branch, after a merge.
    Continue(String),
    /// The review button was pressed.
    Review(String),
    /// Show why a job did not pass, or put that away.
    Explain(String, ActionsJob),
    /// Run a job again.
    Rerun(String, ActionsJob),
    /// Read the Checks panel's lists again.
    ReloadPanel(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(workspace) => {
            read_summary(app, &workspace);
            ship::read(app, &workspace);
            panel::load(app, &workspace);
        }
        Msg::Act(workspace) => {
            match model::offer(app, &workspace).and_then(|offer| offer.next) {
                Some(NextButton::Ask(action)) => ask(app, workspace, Asking::Strip(action)),
                Some(NextButton::Take(step)) => ship::take(app, workspace, step),
                Some(NextButton::GoWithoutBot) => ship::start(app, workspace, true),
                Some(NextButton::StopShipping) => ship::stop(app, workspace),
                None => {}
            }
        }
        Msg::Ship(workspace) => {
            if model::offer(app, &workspace).is_some_and(|offer| offer.ship) {
                ship::start(app, workspace, false);
            }
        }
        Msg::Continue(workspace) => next_branch::start(app, workspace),
        Msg::Review(workspace) => ask(app, workspace, Asking::Review),
        Msg::Explain(workspace, job) => failure::explain(app, &workspace, job),
        Msg::Rerun(workspace, job) => failure::rerun(app, &workspace, job),
        Msg::ReloadPanel(workspace) => panel::load(app, &workspace),
    }
}

pub(super) fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.pull_request
}

pub(super) fn entry_mut<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut Entry> {
    state(app).entry_mut(workspace)
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::WorkspaceGitChanged { workspace } => changed(app, Some(workspace)),
        ArchcarEvent::InventoryChanged { workspace, .. } => changed(app, workspace.as_deref()),
        ArchcarEvent::WorkspaceRenamed { old_name, new_name } => {
            state(app).rename(old_name, new_name);
        }
        ArchcarEvent::ShipRunChanged { run } => ship::changed(app, run),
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
    // Announcements were missed: a run may have moved among them.
    if workspace.is_none() {
        ship::read(app, &shown);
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
    entry.synced_for = pull_request;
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
            ship::read_step(app, &name);
        }
    });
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
        // Not a request to the agent.
        Asking::NewBranch | Asking::Step | Asking::Ship => return,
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
                Asking::NewBranch | Asking::Step | Asking::Ship => return,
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
