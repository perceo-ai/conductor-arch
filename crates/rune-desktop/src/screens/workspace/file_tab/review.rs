//! Review comments on the open file: reading them and adding one.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::workspace::ReviewComment;

use super::super::changes;
use super::in_diff;
use super::update::{Msg, open_file, update};
use crate::daemon::DaemonError;
use crate::domain::workspace_file::{FileComment, LineEntry};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::files as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

pub(super) fn read_comments(app: &mut AppState, workspace: &str, path: &str) {
    let request = ArchcarRequest::ListReviewComments {
        workspace: workspace.to_owned(),
        for_agent: false,
    };
    let (workspace, path) = (workspace.to_owned(), path.to_owned());
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ReviewComments { comments, .. } => comments)
        });
        update(
            app,
            Msg::CommentsLoaded {
                workspace,
                path,
                result,
            },
        );
    });
}

pub(super) fn add_comment(app: &mut AppState, workspace: &str) {
    let Some(file) = open_file(app, workspace) else {
        return;
    };
    let comments = &mut file.comments;
    let body = comments.body.text.trim().to_owned();
    let (line, end) = match LineEntry::parse(&comments.line.text) {
        LineEntry::WholeFile => (None, None),
        LineEntry::Line(line) => (Some(i64::from(line)), None),
        LineEntry::Lines(first, last) => (Some(i64::from(first)), Some(i64::from(last))),
        // The form says what is wrong with the line; nothing is sent.
        LineEntry::Invalid => return,
    };
    if body.is_empty() || comments.adding {
        return;
    }
    comments.adding = true;
    let path = file.path.clone();
    let request = ArchcarRequest::AddReviewComment {
        workspace: workspace.to_owned(),
        file_path: path.clone(),
        line_number: line,
        end_line: end,
        body,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ReviewCommentAdded { comment } => comment)
        });
        update(
            app,
            Msg::CommentAdded {
                workspace,
                path,
                result,
            },
        );
    });
}

pub(super) fn comment_added(
    app: &mut AppState,
    workspace: &str,
    path: &str,
    result: Result<ReviewComment, DaemonError>,
) {
    let Some(file) = app.screens.workspace.file_tab.file_mut(workspace, path) else {
        return;
    };
    let comments = &mut file.comments;
    comments.adding = false;
    let failure = match result {
        Ok(record) => {
            comments.line.clear();
            comments.body.clear();
            let mut list = comments.load.ready().cloned().unwrap_or_default();
            list.push(FileComment::from_record(&record));
            list.sort_by_key(|comment| (comment.line, comment.id));
            comments.load.settle(Ok(list));
            in_diff::place(app, workspace);
            changes::update(app, changes::Msg::CommentsMoved(workspace.to_owned()));
            return;
        }
        Err(DaemonError::Superseded) => return,
        Err(error) => error.to_string(),
    };
    // Electron dropped this failure silently and left the form as it was.
    overlay::toast(
        app,
        Toast::error(copy::COMMENT_NOT_ADDED).detail(&failure),
    );
}

pub(super) fn resolve_comment(app: &mut AppState, workspace: &str, id: i64) {
    let request = ArchcarRequest::ResolveReviewComment {
        workspace: workspace.to_owned(),
        comment_id: id,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response
            .and_then(|response| expect_response!(response, ArchcarResponse::Ack => ()));
        match result {
            Ok(()) => {
                update(app, Msg::CommentsChanged(workspace.clone()));
                changes::update(app, changes::Msg::CommentsMoved(workspace));
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let toast = Toast::error(copy::NOT_RESOLVED).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        }
    });
}
