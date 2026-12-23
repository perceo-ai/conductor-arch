//! Merging and pushing without the agent, for the keyboard shortcuts. Both
//! change something outside the app, so both ask first.

use archductor_core::archcar::protocol::ArchcarRequest;

use super::update::read_summary;
use crate::daemon::DaemonError;
use crate::domain::workspace::PullRequestState;
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;

pub(super) fn confirm_merge(app: &mut AppState, workspace: String) {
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

pub(super) fn confirm_push(app: &mut AppState, workspace: String) {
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
