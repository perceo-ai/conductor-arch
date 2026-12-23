//! The commands that ask the daemon to change something: archive a
//! workspace, push its branch, and create, refresh or merge its pull request.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::CommandId;
use crate::daemon::DaemonError;
use crate::state::AppState;
use crate::strings::commands as copy;
use crate::update::{Msg, update};

/// Send the request behind `id` for `workspace`. The daemon announces what
/// changed; a failure is shown in the sidebar's notice line.
pub(super) fn run(app: &mut AppState, id: CommandId, workspace: String) {
    let Some((request, failed)) = request(id, workspace) else {
        return;
    };
    app.shell.notice = None;
    app.daemon.clone().request(request, move |app, response| {
        if let Err(error) = response.and_then(refusal) {
            app.shell.notice = Some(copy::failed(failed, &error.to_string()));
        }
        update(app, Msg::Refresh);
    });
}

/// The request for a command, and how to name the attempt if it fails.
fn request(id: CommandId, workspace: String) -> Option<(ArchcarRequest, &'static str)> {
    Some(match id {
        CommandId::ArchiveWorkspace => (
            ArchcarRequest::ArchiveWorkspace {
                workspace,
                remove_worktree: false,
            },
            copy::ARCHIVE_FAILED,
        ),
        CommandId::PushBranch => (
            ArchcarRequest::PushBranch {
                workspace,
                force: false,
            },
            copy::PUSH_FAILED,
        ),
        // No title or body: the daemon drafts both from the workspace's
        // summary, as the pull request button does.
        CommandId::CreatePullRequest => (
            ArchcarRequest::CreatePullRequest {
                workspace,
                title: None,
                body: None,
                draft: false,
            },
            copy::CREATE_FAILED,
        ),
        CommandId::RefreshPullRequest => (
            ArchcarRequest::RefreshPullRequest { workspace },
            copy::REFRESH_FAILED,
        ),
        CommandId::MergePullRequest => (
            ArchcarRequest::MergePullRequest {
                workspace,
                method: None,
            },
            copy::MERGE_FAILED,
        ),
        _ => return None,
    })
}

/// These requests are answered with different acknowledgements; all that
/// matters here is whether the daemon refused.
fn refusal(response: ArchcarResponse) -> Result<(), DaemonError> {
    match response {
        ArchcarResponse::Error { message } => Err(DaemonError::Refused(message)),
        _ => Ok(()),
    }
}
