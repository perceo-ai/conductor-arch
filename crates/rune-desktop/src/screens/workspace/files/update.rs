use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::super::Fetch;
use super::super::workbench::{self, model::PanelId};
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
        // An agent at work changes files every second. The list is read
        // only once something shows it: see `sync`.
        Msg::GitChanged(workspace) => {
            app.screens.workspace.files.listing_mut(&workspace).stale = true;
        }
        Msg::Retry(workspace) => {
            app.screens.workspace.files.listing_mut(&workspace).load = Fetch::Loading;
            read(app, &workspace);
        }
        // About the machine the app has left.
        Msg::Listed { result: Err(DaemonError::Superseded), .. } => {}
        Msg::Listed { workspace, result } => {
            let listing = app.screens.workspace.files.listing_mut(&workspace);
            listing.reading = false;
            let result = result.map(|files| {
                listing.replace(files.paths, files.truncated);
            });
            listing.load.settle(result.map_err(|error| error.to_string()));
        }
    }
}

/// Once a frame: read the list if it is on show and out of date. There are
/// many ways for the panel to come on show (a tab, a shortcut, another
/// layout, another pane), and this covers all of them. Returns whether it
/// started a read.
pub fn sync(app: &mut AppState) -> bool {
    let Some(workspace) = app.nav.workspace() else {
        return false;
    };
    let listing = app.screens.workspace.files.listing(workspace);
    let due = listing.stale && !listing.reading;
    // The palette searches the same list.
    if !due || !(app.shell.palette.open || workbench::is_showing(app, PanelId::Files)) {
        return false;
    }
    let workspace = workspace.to_owned();
    read(app, &workspace);
    true
}

/// The daemon decides how many files it lists, and says when there are more.
fn read(app: &mut AppState, workspace: &str) {
    let listing = app.screens.workspace.files.listing_mut(workspace);
    listing.stale = false;
    listing.reading = true;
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
