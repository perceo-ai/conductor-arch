//! Going from one open review comment to the next, across files.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use archductor_core::workspace::ReviewComment;
use rune::El;

use super::super::{diff_viewer, file_tab};
use super::{Msg, Panel, update};
use crate::domain::workspace_file::{CommentState, FileComment};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::changes as copy;
use crate::ui::{self, Ui, icons};

/// An open comment, ordered as a person reads: by file, then by line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stop {
    pub path: String,
    /// `None` for a comment on the file as a whole.
    pub line: Option<u32>,
    pub id: i64,
}

/// The open comments of a workspace, in reading order.
pub(super) fn stops(records: &[ReviewComment]) -> Vec<Stop> {
    let mut stops: Vec<Stop> = records
        .iter()
        .map(|record| (record, FileComment::from_record(record)))
        .filter(|(_, comment)| comment.state == CommentState::Open)
        .map(|(record, comment)| Stop {
            path: record.file_path.clone(),
            line: comment.line,
            id: comment.id,
        })
        .collect();
    stops.sort();
    stops
}

/// The comment after `last`, or the first one from the open file on. After
/// the last comment it starts over.
fn next<'a>(stops: &'a [Stop], last: Option<&Stop>, open: Option<&str>) -> Option<&'a Stop> {
    let after = match (last, open) {
        // Another file was opened since: go on from that one.
        (Some(last), Some(open)) if last.path == open => stops.iter().find(|stop| *stop > last),
        (_, Some(open)) => stops.iter().find(|stop| stop.path.as_str() >= open),
        (Some(last), None) => stops.iter().find(|stop| *stop > last),
        (None, None) => None,
    };
    after.or_else(|| stops.first())
}

pub(super) fn go_to_next(app: &mut AppState, workspace: &str) {
    let screen = &mut app.screens.workspace;
    let open = screen.file_tab.tab(workspace).open.as_ref();
    let open = open.map(|file| file.path.clone());
    let panel = screen.changes.panel_mut(workspace);
    let Some(stop) = next(&panel.comments, panel.last.as_ref(), open.as_deref()).cloned() else {
        return;
    };
    panel.last = Some(stop.clone());
    // A comment is about the file as it is now, not as one commit left it.
    let scope = match &panel.scope {
        WorkspaceChangeScope::Commit { .. } => WorkspaceChangeScope::All,
        scope => scope.clone(),
    };
    let open = file_tab::Msg::OpenIn {
        workspace: workspace.to_owned(),
        path: stop.path,
        scope,
    };
    file_tab::update(app, open);
    if let Some(line) = stop.line {
        diff_viewer::reveal(app, workspace, line);
    }
}

pub(super) fn read(app: &mut AppState, workspace: &str) {
    let request = ArchcarRequest::ListReviewComments {
        workspace: workspace.to_owned(),
        for_agent: false,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ReviewComments { comments, .. } => comments)
        });
        update(app, Msg::CommentsLoaded { workspace, result });
    });
}

/// The button that goes to the next open comment, when there is one.
pub fn next_button(ui: &Ui, workspace: &str, panel: &Panel, key: &'static str) -> Option<El> {
    let open = panel.comments.len();
    let next = Msg::NextComment(workspace.to_owned());
    (open > 0).then(|| {
        ui::icon_button(&icons::MESSAGE_CIRCLE, &copy::next_comment(open))
            .on_press(move |app: &mut AppState| update(app, next.clone()))
            .build(&ui.kit)
            .key(key)
    })
}

#[cfg(test)]
mod tests {
    use super::{Stop, next};

    fn stop(path: &str, line: Option<u32>, id: i64) -> Stop {
        Stop {
            path: path.to_owned(),
            line,
            id,
        }
    }

    #[test]
    fn the_next_comment_goes_on_from_where_the_person_is() {
        let stops = [
            stop("a.rs", None, 4),
            stop("a.rs", Some(7), 1),
            stop("c.rs", Some(2), 2),
            stop("c.rs", Some(2), 3),
        ];
        let id = |last: Option<&Stop>, open| next(&stops, last, open).map(|stop| stop.id);
        assert_eq!(id(None, None), Some(4));
        assert_eq!(id(None, Some("b.rs")), Some(2), "from the open file on");
        assert_eq!(id(None, Some("d.rs")), Some(4), "and round again");
        assert_eq!(id(Some(&stops[0]), Some("a.rs")), Some(1));
        assert_eq!(id(Some(&stops[1]), Some("a.rs")), Some(2));
        assert_eq!(id(Some(&stops[2]), Some("c.rs")), Some(3), "two on a line");
        assert_eq!(id(Some(&stops[3]), Some("c.rs")), Some(4));
        assert_eq!(id(Some(&stops[3]), Some("a.rs")), Some(4), "another file was opened");
        let resolved = stop("a.rs", Some(3), 9);
        assert_eq!(id(Some(&resolved), Some("a.rs")), Some(1), "the last one is gone");
        assert_eq!(next(&[], None, None), None);
    }
}
