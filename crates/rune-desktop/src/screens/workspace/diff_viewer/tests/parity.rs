//! What the Electron diff and commit views did that no other test here
//! drives (`docs/rune/parity/04-panels.md`, sections 3 and 4): the scope a
//! diff is read in and says it shows, answers that arrive late, a failed
//! read and its retry, folding a file away, and when a diff is read again.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRequest, ArchcarResponse, WorkspaceChangeScope,
};

use crate::daemon::DaemonError;
use crate::screens::workspace::Fetch;
use crate::screens::workspace::diff_viewer::{self, Msg, Target};
use crate::screens::workspace::file_tab;
use crate::screens::workspace::tests::review::{
    RETRY, TABLE, WORKSPACE, asked, commit_scope, folded_diff, open, start,
};
use crate::strings::{changes as copy, diff as diff_copy, diff_viewer as viewer_copy};
use crate::testing::Harness;

const SHA: &str = "c7fec7f";

fn send(app: &mut Harness, msg: Msg) {
    app.change(move |state| diff_viewer::update(state, msg));
}

/// Open `path` on its changes in `scope`, as a row of the Changes list
/// on that scope does.
fn open_in(app: &mut Harness, path: &str, scope: WorkspaceChangeScope) {
    let open = file_tab::Msg::OpenIn {
        workspace: WORKSPACE.to_owned(),
        path: path.to_owned(),
        scope,
    };
    app.change(move |state| file_tab::update(state, open));
}

fn git_changed(app: &mut Harness) {
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
}

fn file_diffs(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetWorkspaceDiff { .. })
    })
}

fn commit_diffs(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetCommitDiff { .. })
    })
}

/// Everything the diff says, one name per line.
fn diff_names(app: &Harness) -> String {
    let tree = app.tree();
    tree.find("diff")
        .map(|diff| diff.names().join("\n"))
        .unwrap_or_default()
}

/// Make file diffs fail while the returned switch is on.
fn failing_diffs(app: &Harness) -> Arc<AtomicBool> {
    let failing = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&failing);
    app.daemon.respond(move |request| match request {
        ArchcarRequest::GetWorkspaceDiff { .. } if switch.load(Ordering::SeqCst) => {
            Some(ArchcarResponse::Error {
                message: "git is busy".to_owned(),
            })
        }
        _ => None,
    });
    failing
}

#[test]
fn a_file_diff_is_read_in_the_scope_it_was_opened_in_and_says_so() {
    let mut app = start(false);
    for (scope, label) in [
        (WorkspaceChangeScope::Uncommitted, copy::UNCOMMITTED.to_owned()),
        (commit_scope(), copy::commit(SHA)),
    ] {
        open_in(&mut app, RETRY, scope.clone());
        let read = asked(&app, |request| {
            matches!(
                request,
                ArchcarRequest::GetWorkspaceDiff { workspace, path, scope: asked, .. }
                    if workspace == WORKSPACE && path.as_deref() == Some(RETRY) && *asked == scope
            )
        });
        assert_eq!(read, 1, "{scope:?}");
        assert!(app.has("file-scope"));
        assert!(app.has_text(&label), "{label}: have {:?}", app.texts());
    }
}

#[test]
fn the_same_file_in_another_scope_is_another_diff() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let before = file_diffs(&app);
    // Asking for what is already showing reads nothing.
    open(&mut app, RETRY);
    assert_eq!(file_diffs(&app), before);

    open_in(&mut app, RETRY, WorkspaceChangeScope::Uncommitted);
    assert_eq!(file_diffs(&app), before + 1);
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(
        viewer.open_file(),
        Some((RETRY, &WorkspaceChangeScope::Uncommitted))
    );
}

/// The read the viewer is waiting on, so a test's answer is dropped only
/// for being about another diff.
fn current_read(app: &Harness) -> u64 {
    app.state().screens.workspace.diff_viewer.viewer(WORKSPACE).reads
}

#[test]
fn an_answer_for_a_diff_already_left_is_dropped() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let read = current_read(&app);
    send(
        &mut app,
        Msg::Loaded {
            workspace: WORKSPACE.to_owned(),
            read,
            target: Target::File {
                path: TABLE.to_owned(),
                scope: WorkspaceChangeScope::All,
            },
            result: Ok(folded_diff()),
        },
    );
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(viewer.pane.path(0), Some(RETRY));

    // The same path in another scope is not this diff either.
    let read = current_read(&app);
    send(
        &mut app,
        Msg::Loaded {
            workspace: WORKSPACE.to_owned(),
            read,
            target: Target::File {
                path: RETRY.to_owned(),
                scope: WorkspaceChangeScope::Uncommitted,
            },
            result: Err(DaemonError::Refused("late".to_owned())),
        },
    );
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(viewer.load, Fetch::Ready(()));
    assert!(!app.has("diff-viewer-failed"));
}

#[test]
fn a_diff_being_read_says_it_is_loading() {
    let mut app = start(false);
    open(&mut app, RETRY);
    app.change(|state| {
        state.screens.workspace.diff_viewer.viewer_mut(WORKSPACE).load = Fetch::Loading;
    });
    let tree = app.tree();
    let loading = tree.find("diff-viewer-loading").expect("the loading line");
    assert_eq!(loading.role, "status");
    assert!(app.has_text(viewer_copy::LOADING));
    assert!(!app.has("diff"));
}

#[test]
fn a_diff_that_cannot_be_read_says_so_and_can_be_tried_again() {
    let mut app = start(false);
    let failing = failing_diffs(&app);
    open(&mut app, RETRY);
    let tree = app.tree();
    let failed = tree.find("diff-viewer-failed").expect("the failure is on screen");
    assert_eq!(failed.role, "alert");
    assert!(app.has_text(viewer_copy::FAILED));
    assert!(!app.has("diff"));

    failing.store(false, Ordering::SeqCst);
    app.click("diff-viewer-retry");
    assert!(!app.has("diff-viewer-failed"));
    assert!(app.has("diff"), "have {:?}", app.keys());
}

#[test]
fn a_failed_reread_keeps_the_diff_that_is_showing() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let before = file_diffs(&app);
    let failing = failing_diffs(&app);
    git_changed(&mut app);
    assert_eq!(file_diffs(&app), before + 1);
    assert!(app.has("diff"));
    assert!(!app.has("diff-viewer-failed"));
    failing.store(false, Ordering::SeqCst);
}

#[test]
fn folding_a_file_hides_its_lines_until_it_is_unfolded() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let added = diff_copy::added_line(44, "        self.attempt > limit");
    assert!(diff_names(&app).contains(&added));

    app.click_role("button", diff_copy::COLLAPSE_FILE);
    let names = diff_names(&app);
    assert!(!names.contains(&added), "a folded file shows no lines: {names}");
    assert!(names.contains(diff_copy::EXPAND_FILE), "{names}");
    assert!(names.contains(RETRY), "its header stays");

    // A refresh does not undo the fold.
    git_changed(&mut app);
    assert!(!diff_names(&app).contains(&added));

    app.click_role("button", diff_copy::EXPAND_FILE);
    assert!(diff_names(&app).contains(&added));
}

#[test]
fn a_commit_is_read_whole_and_never_read_again() {
    let mut app = start(false);
    send(
        &mut app,
        Msg::OpenCommit {
            workspace: WORKSPACE.to_owned(),
            sha: SHA.to_owned(),
        },
    );
    let whole = asked(&app, |request| {
        matches!(
            request,
            ArchcarRequest::GetCommitDiff { workspace, commit, path: None }
                if workspace == WORKSPACE && commit == SHA
        )
    });
    assert_eq!(whole, 1);
    assert!(app.has("diff-commit"), "have {:?}", app.keys());
    assert!(!app.has("diff-viewer-scope"), "a commit has no scope to name");

    // A commit never changes, so git activity does not read it again.
    git_changed(&mut app);
    app.dispatch(crate::update::Msg::Resync);
    assert_eq!(commit_diffs(&app), 1);
    assert!(app.has("diff-commit"));
}

#[test]
fn closing_a_diff_puts_it_away_and_lets_go_of_its_row() {
    let mut app = start(false);
    open(&mut app, RETRY);
    assert!(app.has("file-tab"));
    app.click("file-close");
    assert!(!app.has("file-tab"), "have {:?}", app.keys());
    assert!(!app.has("diff"));
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(viewer.target, None);
    assert!(!viewer.pane.has_files());
    let tree = app.tree();
    let row = tree.find(&format!("change-{RETRY}")).expect("the file's row");
    assert!(!row.has_state("selected"));

    // Git activity has nothing to read once it is closed.
    let before = file_diffs(&app);
    git_changed(&mut app);
    assert_eq!(file_diffs(&app), before);
}

#[test]
fn closing_a_commit_puts_it_away() {
    let mut app = start(false);
    app.click("changes-scope-trigger");
    app.click("changes-scope-option-4");
    app.click("changes-open-commit");
    assert!(app.has("diff-commit"), "have {:?}", app.keys());
    app.click("diff-viewer-close");
    assert!(!app.has("diff-viewer"));
    assert!(!app.has("diff-commit"));
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(viewer.target, None);
    assert!(viewer.pane.commit().is_none());
}
