use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::super::Fetch;
use super::super::file_hooks::is_showing;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;

/// The daemon's answer: the paths, and whether there are more.
#[derive(Debug, Clone)]
pub struct Files {
    pub paths: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The workspace came on screen.
    Show(String),
    /// The daemon says the workspace's files moved.
    GitChanged(String),
    /// Read again after a failure, from the "Try again" button.
    Retry(String),
    Listed {
        workspace: String,
        result: Result<Files, DaemonError>,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(workspace) => {
            let files = &mut app.screens.workspace.files;
            let first = !files.has(&workspace);
            let listing = files.listing_mut(&workspace);
            if first || std::mem::take(&mut listing.stale) {
                read(app, &workspace);
            }
        }
        Msg::GitChanged(workspace) => {
            if !app.screens.workspace.files.has(&workspace) {
                return;
            }
            if is_showing(app, &workspace) {
                read(app, &workspace);
            } else {
                app.screens.workspace.files.listing_mut(&workspace).stale = true;
            }
        }
        Msg::Retry(workspace) => {
            app.screens.workspace.files.listing_mut(&workspace).load = Fetch::Loading;
            read(app, &workspace);
        }
        Msg::Listed { workspace, result } => {
            let listing = app.screens.workspace.files.listing_mut(&workspace);
            let result = result.map(|files| listing.replace(files.paths, files.truncated));
            listing.load.settle(result.map_err(|error| error.to_string()));
        }
    }
}

/// The daemon decides how many files it lists, and says when there are more.
fn read(app: &mut AppState, workspace: &str) {
    let request = ArchcarRequest::ListWorkspaceFiles {
        workspace: workspace.to_owned(),
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceFiles { files, truncated, .. } => Files {
                paths: files,
                truncated,
            })
        });
        update(app, Msg::Listed { workspace, result });
    });
}
