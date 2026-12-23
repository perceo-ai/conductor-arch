//! The diff viewer: file diffs, folds, truncation, commits and copying.

mod parity;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use rune_kit::diff::{LineRange, LineRef, Side};

use crate::screens::workspace::tests::review::{WORKSPACE, RETRY, TABLE, BIG, CURVE, RENAMED, asked, open, start};
use crate::screens::workspace::{Fetch};
use crate::strings::{changes as copy, diff as diff_copy, diff_viewer as viewer_copy};
use crate::testing::{Harness};

#[test]
fn opening_a_file_shows_its_diff_in_the_lists_scope() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(
        viewer.target,
        Some(super::Target::File {
            path: RETRY.to_owned(),
            scope: WorkspaceChangeScope::All,
        })
    );
    assert_eq!(viewer.load, Fetch::Ready(()));
    assert!(app.has_text(RETRY));
    assert!(app.has_text(copy::ALL));

    let tree = app.dump_tree("diff-small");
    assert!(
        tree.find(&format!("change-{RETRY}"))
            .unwrap()
            .has_state("selected")
    );
    let names = tree.find("diff").unwrap().names();
    assert!(
        names.contains(&"src/retry.rs, 4 added, 3 removed"),
        "the file header says its counts in words: {names:#?}"
    );
    let added = diff_copy::added_line(44, "        self.attempt > limit");
    let removed = diff_copy::removed_line(43, "        self.attempt >= limit");
    assert!(
        names.contains(&added.as_str()) && names.contains(&removed.as_str()),
        "added and removed lines are told apart in words: {names:#?}"
    );
    app.assert_accessible();
    app.snapshot("diff-small-dark");

    let mut light = start(true);
    open(&mut light, RETRY);
    light.snapshot("diff-small-light");

    // The diff is the file tab's Diff view: closing the file puts it away.
    assert!(app.has("file-tab") && app.has("file-scope"));
    app.click("file-close");
    assert!(!app.has("file-tab") && !app.has("diff"));
}

#[test]
fn a_long_diff_folds_the_lines_between_its_hunks() {
    for (light, name) in [(false, "diff-folded-dark"), (true, "diff-folded-light")] {
        let mut app = start(light);
        open(&mut app, TABLE);
        let names = app.tree().find("diff").unwrap().names().join("\n");
        assert!(
            names.contains(&diff_copy::unchanged_lines(133)),
            "the 133 lines between the first two hunks are folded: {names}"
        );
        app.assert_accessible();
        app.snapshot(name);
    }
}

#[test]
fn unfolding_reads_the_file_only_where_the_working_tree_is_the_new_side() {
    let mut app = start(false);
    open(&mut app, TABLE);
    let reads = |app: &Harness| {
        asked(app, |request| {
            matches!(request, ArchcarRequest::ReadWorkspaceFile { .. })
        })
    };
    let fetch = super::Msg::FetchText {
        workspace: WORKSPACE.to_owned(),
        file: 0,
    };
    app.change(|state| super::update(state, fetch.clone()));
    assert_eq!(reads(&app), 1);

    app.change(|state| {
        super::update(
            state,
            super::Msg::OpenCommit {
                workspace: WORKSPACE.to_owned(),
                sha: "c7fec7f".to_owned(),
            },
        );
        super::update(state, fetch.clone());
    });
    assert_eq!(reads(&app), 1, "a commit's files are not the working tree");
}

#[test]
fn a_truncated_diff_says_so_above_what_arrived() {
    for (light, name) in [(false, "diff-truncated-dark"), (true, "diff-truncated-light")] {
        let mut app = start(light);
        open(&mut app, BIG);
        let notice = diff_copy::truncated(200_000);
        let tree = app.tree();
        let status = tree.find("diff-truncated").unwrap();
        assert_eq!(status.role, "status");
        assert_eq!(status.name.as_deref(), Some(notice.as_str()));
        assert!(notice.contains("200 KB"));
        let names = tree.find("diff").unwrap().names().join("\n");
        assert!(
            !names.contains("Diff truncated"),
            "the daemon's notice is not drawn as a line of the file"
        );
        app.assert_accessible();
        app.snapshot(name);
    }
}

#[test]
fn binary_and_renamed_files_say_what_they_are() {
    for (light, suffix) in [(false, "dark"), (true, "light")] {
        let mut app = start(light);
        open(&mut app, CURVE);
        assert!(app.has_text(diff_copy::BINARY_FILE));
        app.assert_accessible();
        app.snapshot(&format!("diff-binary-{suffix}"));

        open(&mut app, RENAMED);
        let names = app.tree().find("diff").unwrap().names().join("\n");
        assert!(
            names.contains("src/new_name.rs, renamed from src/old_name.rs"),
            "{names}"
        );
        assert!(app.has_text(diff_copy::RENAMED));
        assert!(app.has_text(diff_copy::MOVED_UNCHANGED), "{names}");
        app.assert_accessible();
        app.snapshot(&format!("diff-rename-{suffix}"));
    }
}

#[test]
fn the_commit_view_shows_the_message_and_every_file() {
    for (light, name) in [(false, "commit-view-dark"), (true, "commit-view-light")] {
        let mut app = start(light);
        app.click("changes-scope-trigger");
        app.click("changes-scope-option-4");
        app.click("changes-open-commit");
        let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
        assert_eq!(
            viewer.target,
            Some(super::Target::Commit {
                sha: "c7fec7f".to_owned()
            })
        );
        assert!(app.has_text("Commit c7fec7f"));
        assert!(app.has_text("Add jitter to retry backoff"));
        assert!(app.has_text(
            "Clients that failed together should not retry together."
        ));
        assert!(app.has_text(&diff_copy::commit_byline(
            "Ada Example",
            "Tue Dec 1 10:00:00 2026 +0000"
        )));
        let tree = app.dump_tree("commit-view");
        let names = tree.find("diff").unwrap().names().join("\n");
        for path in ["NOTES.md", CURVE, "legacy.toml", "retry.toml", RENAMED, RETRY] {
            assert!(names.contains(path), "{path} is in the commit: {names}");
        }
        app.assert_accessible();
        app.snapshot(name);
    }
}

#[test]
fn copying_selected_lines_keeps_their_signs() {
    let mut app = start(false);
    open(&mut app, RETRY);
    assert!(!app.has("diff-copy-lines"));
    app.change(|state| {
        let viewer = state.screens.workspace.diff_viewer.viewer_mut(WORKSPACE);
        viewer.pane.select(LineRange {
            file: 0,
            start: LineRef::new(Side::Old, 43),
            end: LineRef::new(Side::New, 44),
        });
    });
    let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
    assert_eq!(
        viewer.pane.selected_text().as_deref(),
        Some("-        self.attempt >= limit\n+        self.attempt > limit")
    );
    assert!(app.has_text(&diff_copy::lines_selected(2)));
    let tree = app.tree();
    let button = tree.find("diff-copy-lines").unwrap();
    assert_eq!(button.role, "button");
    assert_eq!(button.name.as_deref(), Some(diff_copy::COPY_LINES));
    app.assert_accessible();
    app.snapshot("diff-selection-dark");
    app.click("diff-copy-lines");
    assert_eq!(
        app.take_copied().as_deref(),
        Some("-        self.attempt >= limit\n+        self.attempt > limit"),
        "what lands on the clipboard has the signs"
    );
    app.click("diff-clear-selection");
    assert!(!app.has("diff-copy-lines"));
}

#[test]
fn an_empty_scope_and_an_unchanged_file_have_their_own_words() {
    let mut app = start(false);
    app.daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceChanges { workspace, scope } => {
            Some(ArchcarResponse::WorkspaceChanges {
                workspace: workspace.clone(),
                scope: scope.clone(),
                files: Vec::new(),
            })
        }
        _ => None,
    });
    app.click("changes-scope-trigger");
    app.click("changes-scope-option-1");
    assert!(app.has_text(copy::NONE_UNCOMMITTED));
    assert!(!app.has("changes-count"));

    app.change(|state| {
        crate::screens::workspace::file_tab::update(
            state,
            crate::screens::workspace::file_tab::Msg::OpenIn {
                workspace: WORKSPACE.to_owned(),
                path: "untouched.rs".to_owned(),
                scope: WorkspaceChangeScope::Uncommitted,
            },
        );
    });
    assert!(app.has("diff-viewer-no-diff"));
    assert!(app.has_text(viewer_copy::NO_DIFF));
    app.assert_accessible();
    app.snapshot("diff-empty-dark");
}

#[test]
fn a_diff_read_before_leaving_does_not_replace_the_one_read_on_return() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use archductor_core::archcar::protocol::ArchcarEvent;

    use crate::state::Route;
    use crate::update::Msg as ShellMsg;

    let mut app = start(false);
    open(&mut app, RETRY);
    // Whichever diff read is answered first sees the file as it is now;
    // one answered after it carries the patch from before.
    let answered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&answered);
    app.daemon.respond(move |request| match request {
        ArchcarRequest::GetWorkspaceDiff { workspace, .. } => {
            let line = if count.fetch_add(1, Ordering::SeqCst) == 0 { "fresh" } else { "stale" };
            Some(ArchcarResponse::WorkspaceDiff {
                workspace: workspace.clone(),
                diff: format!(
                    "diff --git a/{RETRY} b/{RETRY}\n--- a/{RETRY}\n+++ b/{RETRY}\n@@ -1 +1 @@\n-before\n+{line}\n"
                ),
            })
        }
        _ => None,
    });
    let daemon = app.state().daemon.clone();
    daemon.park();
    // A read goes out, and the person leaves before it answers.
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: "sidebar-polish".to_owned(),
    }));
    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    // Newest first: the read made on return lands before the earlier one.
    while daemon.release_newest() {
        app.settle();
    }
    assert_eq!(answered.load(Ordering::SeqCst), 2, "one read before leaving, one on return");
    let names = app.tree().find("diff").expect("the diff").names().join("\n");
    assert!(names.contains("fresh"), "the diff read on return stays: {names}");
    assert!(!names.contains("stale"), "{names}");
}
