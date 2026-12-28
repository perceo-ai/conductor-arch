use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};

use rune::Tx;

use super::super::{Fetch, file_tab, is_showing};
use super::{Target, put_away};
use crate::daemon::DaemonError;
use crate::domain::patch::Patch;
use crate::expect_response;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub enum Msg {
    OpenFile {
        workspace: String,
        path: String,
        scope: WorkspaceChangeScope,
    },
    OpenCommit {
        workspace: String,
        sha: String,
    },
    Close(String),
    /// Show or leave out changes that are only in spaces.
    IgnoreWhitespace {
        workspace: String,
        on: bool,
    },
    /// Read again after a failure, from the "Try again" button.
    Retry(String),
    /// The daemon says the workspace's files or commits moved.
    GitChanged(String),
    Loaded {
        workspace: String,
        target: Target,
        /// Which of the viewer's reads this answers.
        read: u64,
        result: Result<String, DaemonError>,
    },
    /// Someone unfolded unchanged lines in the file at this index, and the
    /// view needs the file's whole text to show them.
    FetchText {
        workspace: String,
        file: usize,
    },
    TextLoaded {
        workspace: String,
        target: Target,
        file: usize,
        result: Result<String, DaemonError>,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::OpenFile {
            workspace,
            path,
            scope,
        } => open(app, &workspace, Target::File { path, scope }),
        Msg::OpenCommit { workspace, sha } => open(app, &workspace, Target::Commit { sha }),
        Msg::Close(workspace) => {
            let viewer = app.screens.workspace.diff_viewer.viewer_mut(&workspace);
            viewer.target = None;
            viewer.pane.clear();
            // A commit was in front of the open file: its diff comes back.
            file_tab::show_diff(app, &workspace);
        }
        Msg::IgnoreWhitespace { workspace, on } => {
            let viewer = app.screens.workspace.diff_viewer.viewer_mut(&workspace);
            viewer.ignore_whitespace = on;
            viewer.load = Fetch::Loading;
            read(app, &workspace);
        }
        Msg::Retry(workspace) => {
            app.screens.workspace.diff_viewer.viewer_mut(&workspace).load = Fetch::Loading;
            read(app, &workspace);
        }
        Msg::GitChanged(workspace) => {
            // A commit never changes; a file's diff does, under the reader.
            let viewer = app.screens.workspace.diff_viewer.viewer(&workspace);
            if viewer.open_file().is_some() && is_showing(app, &workspace) {
                read(app, &workspace);
            }
        }
        Msg::Loaded {
            workspace,
            target,
            read,
            result,
        } => {
            let viewer = app.screens.workspace.diff_viewer.viewer_mut(&workspace);
            // An answer for something the person has since left, or one a
            // later read of the same diff has overtaken.
            if viewer.target.as_ref() != Some(&target) || viewer.reads != read {
                return;
            }
            let result = result.map(|text| viewer.pane.show(Patch::parse(&text)));
            viewer.load.settle(result.map_err(|error| error.to_string()));
            file_tab::place(app, &workspace);
        }
        Msg::FetchText { workspace, file } => fetch_text(app, &workspace, file),
        Msg::TextLoaded {
            workspace,
            target,
            file,
            result,
        } => {
            let viewer = app.screens.workspace.diff_viewer.viewer_mut(&workspace);
            if viewer.target.as_ref() != Some(&target) {
                return;
            }
            match result {
                Ok(text) => viewer.pane.attach_text(file, &text),
                Err(_) => viewer.pane.text_unavailable(file),
            }
        }
    }
}

/// The diff view is coming back on screen after being away: a workspace
/// returned to, or the file tab back on its Diff view. It takes a new place
/// in the tree, so the kit draws its rows afresh and does not reuse ones it
/// drew before the view went away.
pub fn came_back(app: &mut AppState, workspace: &str) {
    app.screens.workspace.diff_viewer.viewer_mut(workspace).shown += 1;
}

/// Scroll the open file's diff to `line` of the file as it is now, as soon
/// as the diff is here.
pub fn reveal(app: &mut AppState, workspace: &str, line: u32) {
    app.screens.workspace.diff_viewer.viewer_mut(workspace).reveal = Some(line);
}

/// Once a frame: put away a diff that is no longer shown, and scroll to the
/// line asked for. Returns whether it moved.
pub fn on_tick(app: &mut AppState, tx: &mut Tx) -> bool {
    put_away::on_tick(app, tx);
    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
        return false;
    };
    let viewer = app.screens.workspace.diff_viewer.viewer(&workspace);
    if viewer.reveal.is_none() || viewer.load != Fetch::Ready(()) {
        return false;
    }
    let viewer = app.screens.workspace.diff_viewer.viewer_mut(&workspace);
    if let Some(line) = viewer.reveal.take() {
        viewer.pane.scroll_to_line(line, tx);
    }
    true
}

fn open(app: &mut AppState, workspace: &str, target: Target) {
    let viewer = app.screens.workspace.diff_viewer.viewer_mut(workspace);
    if viewer.target.as_ref() == Some(&target) {
        return;
    }
    viewer.target = Some(target);
    viewer.reveal = None;
    viewer.load = Fetch::Loading;
    viewer.shown += 1;
    viewer.pane.clear();
    read(app, workspace);
}

fn read(app: &mut AppState, workspace: &str) {
    let viewer = app.screens.workspace.diff_viewer.viewer_mut(workspace);
    let Some(target) = viewer.target.clone() else {
        return;
    };
    viewer.reads = viewer.reads.wrapping_add(1);
    let read = viewer.reads;
    let workspace = workspace.to_owned();
    let request = match &target {
        Target::File { path, scope } => ArchcarRequest::GetWorkspaceDiff {
            workspace: workspace.clone(),
            path: Some(path.clone()),
            scope: scope.clone(),
            ignore_whitespace: viewer.ignore_whitespace,
        },
        Target::Commit { sha } => ArchcarRequest::GetCommitDiff {
            workspace: workspace.clone(),
            commit: sha.clone(),
            path: None,
        },
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| match response {
            ArchcarResponse::WorkspaceDiff { diff, .. }
            | ArchcarResponse::CommitDiff { diff, .. } => Ok(diff),
            ArchcarResponse::Error { message } => Err(DaemonError::Refused(message)),
            _ => Err(DaemonError::UnexpectedResponse),
        });
        update(
            app,
            Msg::Loaded {
                workspace,
                target,
                read,
                result,
            },
        );
    });
}

/// Read a file's whole text so its folded lines can open. Only the working
/// tree can be read, so this works where the diff's new side *is* the
/// working tree: all changes and uncommitted changes. A commit's folds stay
/// closed.
fn fetch_text(app: &mut AppState, workspace: &str, file: usize) {
    let viewer = app.screens.workspace.diff_viewer.viewer_mut(workspace);
    let target = viewer.target.clone();
    let readable = matches!(
        &target,
        Some(Target::File {
            scope: WorkspaceChangeScope::All | WorkspaceChangeScope::Uncommitted,
            ..
        })
    );
    let path = viewer.pane.path(file).map(str::to_owned);
    let (Some(target), Some(path), true) = (target, path, readable) else {
        viewer.pane.text_unavailable(file);
        return;
    };
    let request = ArchcarRequest::ReadWorkspaceFile {
        workspace: workspace.to_owned(),
        path,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceFileContent { content, .. } => content)
        });
        update(
            app,
            Msg::TextLoaded {
                workspace,
                target,
                file,
                result,
            },
        );
    });
}
