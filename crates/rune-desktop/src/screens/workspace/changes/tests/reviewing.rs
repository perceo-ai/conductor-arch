//! Reading through the changed files: the filter, the viewed marks, spaces
//! left out, and going from comment to comment.

use std::sync::Mutex;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};

use crate::screens::workspace::file_tests::comment;
use crate::screens::workspace::tests::review::{
    BIG, RETRY, SMALL, TABLE, WORKSPACE, asked, commit_scope, file, open, start,
};
use crate::strings::{changes as copy, diff_viewer as diff_copy};
use crate::testing::Harness;

fn row(path: &str) -> String {
    format!("change-{path}")
}

/// A daemon that keeps the viewed marks it is given.
fn keeps_marks(app: &Harness) {
    let marked = Mutex::new(Vec::<String>::new());
    app.daemon.respond(move |request| {
        let mut marked = marked.lock().unwrap();
        match request {
            ArchcarRequest::SetFileViewed { path, viewed, .. } => {
                marked.retain(|have| have != path);
                if *viewed {
                    marked.push(path.clone());
                }
                Some(ArchcarResponse::Ack)
            }
            ArchcarRequest::GetWorkspaceChanges { workspace, scope } => {
                let mut files = vec![file(TABLE, Some((3, 3))), file(RETRY, Some((4, 3)))];
                for file in &mut files {
                    file.viewed = marked.contains(&file.path);
                }
                Some(ArchcarResponse::WorkspaceChanges {
                    workspace: workspace.clone(),
                    scope: scope.clone(),
                    files,
                })
            }
            _ => None,
        }
    });
}

#[test]
fn the_filter_lists_the_files_with_that_in_their_path() {
    let mut app = start(false);
    app.type_into("changes-filter", "RETRY");
    assert!(app.has(&row(RETRY)));
    assert!(!app.has(&row(BIG)));
    app.assert_accessible();
    app.snapshot("changes-filter-dark");

    app.type_into("changes-filter", "zzz");
    assert!(app.has("changes-no-match") && app.has_text(copy::NO_MATCH));
    app.click("changes-filter-clear");
    assert!(app.has(&row(BIG)) && app.has(&row(RETRY)));
}

#[test]
fn a_file_marked_as_viewed_is_counted_and_can_be_unmarked() {
    let mut app = start(false);
    keeps_marks(&app);
    open(&mut app, RETRY);
    app.click("file-viewed");
    assert!(app.has_text(&copy::viewed_count(1, 2)));
    let tree = app.tree();
    assert_eq!(
        tree.find(&row(RETRY)).unwrap().description.as_deref(),
        Some("src/retry.rs, 4 added, 3 removed, viewed")
    );
    app.assert_accessible();
    app.snapshot("changes-viewed-dark");

    app.click("file-viewed");
    assert!(app.has_text(&copy::file_count(2)));
}

#[test]
fn a_mark_the_service_refuses_is_taken_back() {
    let mut app = start(false);
    app.daemon.respond(|request| match request {
        ArchcarRequest::SetFileViewed { .. } => Some(ArchcarResponse::Error {
            message: "the database is locked".to_owned(),
        }),
        _ => None,
    });
    open(&mut app, RETRY);
    app.click("file-viewed");
    assert!(app.has_text(copy::NOT_MARKED));
    assert!(app.has_text(&copy::file_count(5)), "nothing is marked");
}

#[test]
fn a_commits_files_cannot_be_marked() {
    let mut app = start(false);
    app.change(|state| {
        super::super::update(
            state,
            super::super::Msg::ChooseScope {
                workspace: WORKSPACE.to_owned(),
                scope: commit_scope(),
            },
        );
    });
    open(&mut app, RETRY);
    assert!(app.has("file-ignore-whitespace") && !app.has("file-viewed"));
}

#[test]
fn changes_in_spaces_can_be_left_out() {
    let mut app = start(false);
    app.daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceDiff {
            workspace,
            ignore_whitespace,
            ..
        } => Some(ArchcarResponse::WorkspaceDiff {
            workspace: workspace.clone(),
            diff: if *ignore_whitespace { "" } else { SMALL }.to_owned(),
        }),
        _ => None,
    });
    open(&mut app, RETRY);
    assert!(app.has("diff"));
    app.click("file-ignore-whitespace");
    assert!(app.has_text(diff_copy::ONLY_WHITESPACE));
    app.assert_accessible();
    app.snapshot("diff-only-whitespace-dark");
    app.click("file-ignore-whitespace");
    assert!(app.has("diff") && !app.has_text(diff_copy::ONLY_WHITESPACE));
}

#[test]
fn the_next_comment_opens_its_file_at_its_line() {
    let mut app = start(false);
    assert!(!app.has("changes-next-comment"), "no comments, no button");
    app.daemon.respond(|request| match request {
        ArchcarRequest::ListReviewComments { workspace, .. } => Some(ArchcarResponse::ReviewComments {
            workspace: workspace.clone(),
            comments: vec![
                comment(1, RETRY, Some(44), "Off by one?", "open"),
                comment(2, TABLE, Some(423), "Why u64?", "open"),
                comment(3, BIG, Some(1), "Done", "resolved"),
            ],
        }),
        _ => None,
    });
    app.change(|state| {
        super::super::update(state, super::super::Msg::CommentsMoved(WORKSPACE.to_owned()));
    });
    let shown = |app: &Harness| {
        let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
        viewer.open_file().map(|(path, _)| path.to_owned())
    };
    app.click("changes-next-comment");
    assert_eq!(shown(&app).as_deref(), Some(TABLE));
    let line = crate::strings::diff::added_line(
        423,
        "    let total = cells.iter().copied().sum::<u64>();",
    );
    let tree = app.tree();
    assert!(
        tree.find("diff").unwrap().names().contains(&line.as_str()),
        "scrolled to it, far down the file"
    );
    app.snapshot("diff-next-comment-dark");
    app.click("file-next-comment");
    assert_eq!(shown(&app).as_deref(), Some(RETRY));
    app.click("file-next-comment");
    assert_eq!(shown(&app).as_deref(), Some(TABLE), "round again");
    let all = |request: &ArchcarRequest| {
        matches!(request, ArchcarRequest::GetWorkspaceDiff { scope, .. }
            if *scope == WorkspaceChangeScope::All)
    };
    assert_eq!(asked(&app, all), 3);
}
