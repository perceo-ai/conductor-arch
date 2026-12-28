use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};

use archductor_core::workspace::ReviewComment;

use super::super::{Fetch, is_showing};
use super::comments;
use crate::daemon::DaemonError;
use crate::domain::changes::ChangedFile;
use crate::domain::commits;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::changes as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// How many recent commits the scope picker offers.
const RECENT_COMMITS: u32 = 15;

#[derive(Debug, Clone)]
pub enum Msg {
    /// The workspace came on screen.
    Show(String),
    ChooseScope {
        workspace: String,
        scope: WorkspaceChangeScope,
    },
    /// Read again after a failure, from the "Try again" button.
    Retry(String),
    /// The daemon says the workspace's files or commits moved.
    GitChanged(String),
    FilesLoaded {
        workspace: String,
        scope: WorkspaceChangeScope,
        result: Result<Vec<ChangedFile>, DaemonError>,
    },
    CommitsLoaded {
        workspace: String,
        result: Result<String, DaemonError>,
    },
    /// Mark a file as viewed, or take the mark back.
    SetViewed {
        workspace: String,
        path: String,
        viewed: bool,
    },
    ClearFilter(String),
    CommentsLoaded {
        workspace: String,
        result: Result<Vec<ReviewComment>, DaemonError>,
    },
    /// The workspace's review comments are not what they were.
    CommentsMoved(String),
    NextComment(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(workspace) => {
            // A first visit starts on "loading"; a return visit re-reads
            // behind what is already listed.
            app.screens.workspace.changes.panel_mut(&workspace);
            read(app, &workspace);
        }
        Msg::ChooseScope { workspace, scope } => {
            let panel = app.screens.workspace.changes.panel_mut(&workspace);
            if panel.scope == scope {
                return;
            }
            panel.scope = scope;
            panel.files = Fetch::Loading;
            read_files(app, &workspace);
        }
        Msg::Retry(workspace) => {
            app.screens.workspace.changes.panel_mut(&workspace).files = Fetch::Loading;
            read(app, &workspace);
        }
        Msg::GitChanged(workspace) => {
            if app.screens.workspace.changes.opened(&workspace) && is_showing(app, &workspace) {
                read(app, &workspace);
            }
        }
        Msg::FilesLoaded {
            workspace,
            scope,
            result,
        } => {
            let panel = app.screens.workspace.changes.panel_mut(&workspace);
            // An answer for a scope the person has since left is not for
            // this list.
            if panel.scope == scope {
                panel.files.settle(result.map_err(|error| error.to_string()));
            }
        }
        Msg::CommitsLoaded { workspace, result } => {
            // A failed read keeps the commits already offered.
            if let Ok(log) = result {
                let branch = app
                    .inventory
                    .workspace(&workspace)
                    .map(|facts| facts.branch.clone())
                    .unwrap_or_default();
                let commits = commits::parse_log(&log, &[branch.as_str()]);
                app.screens.workspace.changes.panel_mut(&workspace).commits = commits;
            }
        }
        Msg::SetViewed {
            workspace,
            path,
            viewed,
        } => set_viewed(app, &workspace, path, viewed),
        Msg::ClearFilter(workspace) => {
            app.screens.workspace.changes.panel_mut(&workspace).filter.clear();
        }
        Msg::CommentsLoaded { workspace, result } => {
            // A failed read keeps the comments already known.
            if let Ok(records) = result {
                let stops = comments::stops(&records);
                app.screens.workspace.changes.panel_mut(&workspace).comments = stops;
            }
        }
        Msg::CommentsMoved(workspace) => comments::read(app, &workspace),
        Msg::NextComment(workspace) => comments::go_to_next(app, &workspace),
    }
}

fn read(app: &mut AppState, workspace: &str) {
    read_files(app, workspace);
    read_commits(app, workspace);
    comments::read(app, workspace);
}

/// The mark shows at once. The list is read again whatever the answer: it
/// says how the file stands, also when it changed in the meantime.
fn set_viewed(app: &mut AppState, workspace: &str, path: String, viewed: bool) {
    let panel = app.screens.workspace.changes.panel_mut(workspace);
    panel.set_viewed(&path, viewed);
    let request = ArchcarRequest::SetFileViewed {
        workspace: workspace.to_owned(),
        path,
        viewed,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response
            .and_then(|response| expect_response!(response, ArchcarResponse::Ack => ()));
        match result {
            Ok(()) => {}
            Err(DaemonError::Superseded) => return,
            Err(error) => {
                let toast = Toast::error(copy::NOT_MARKED).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        }
        read_files(app, &workspace);
    });
}

fn read_files(app: &mut AppState, workspace: &str) {
    let scope = app.screens.workspace.changes.panel(workspace).scope.clone();
    let request = ArchcarRequest::GetWorkspaceChanges {
        workspace: workspace.to_owned(),
        scope: scope.clone(),
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response
            .and_then(|response| {
                expect_response!(response, ArchcarResponse::WorkspaceChanges { files, .. } => files)
            })
            .map(|files| files.into_iter().map(ChangedFile::from).collect());
        update(
            app,
            Msg::FilesLoaded {
                workspace,
                scope,
                result,
            },
        );
    });
}

fn read_commits(app: &mut AppState, workspace: &str) {
    let request = ArchcarRequest::GetRecentCommits {
        workspace: workspace.to_owned(),
        limit: Some(RECENT_COMMITS),
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::RecentCommits { log, .. } => log)
        });
        update(app, Msg::CommitsLoaded { workspace, result });
    });
}
