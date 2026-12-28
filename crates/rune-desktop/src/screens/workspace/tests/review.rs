//! The Changes panel and the diff viewer inside a pane, against a fake
//! daemon that answers with diffs recorded from git
//! (`domain/patch/fixtures`). The helpers here also serve the two panels'
//! own tests.

use std::fmt::Write as _;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use archductor_core::workspace::DiffFileSummary;

use crate::state::Route;
use crate::strings::{changes as copy, diff as diff_copy};
use crate::testing::{FakeDaemon, Harness, fixtures};

pub(in crate::screens::workspace) const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;
pub(in crate::screens::workspace) const SMALL: &str = include_str!("../../../domain/patch/fixtures/small.diff");
pub(in crate::screens::workspace) const MIXED: &str = include_str!("../../../domain/patch/fixtures/mixed.diff");
pub(in crate::screens::workspace) const COMMIT_SHOW: &str = include_str!("../../../domain/patch/fixtures/commit_show.diff");
pub(in crate::screens::workspace) const TRUNCATED: &str = include_str!("../../../domain/patch/fixtures/truncated.diff");
pub(in crate::screens::workspace) const RECENT_COMMITS: &str = include_str!("../../../domain/patch/fixtures/recent_commits.log");

pub(in crate::screens::workspace) const RETRY: &str = "src/retry.rs";
pub(in crate::screens::workspace) const TABLE: &str = "generated/table.rs";
pub(in crate::screens::workspace) const BIG: &str = "big.txt";
pub(in crate::screens::workspace) const CURVE: &str = "assets/curve.png";
pub(in crate::screens::workspace) const RENAMED: &str = "src/new_name.rs";

pub(in crate::screens::workspace) fn file(path: &str, counts: Option<(usize, usize)>) -> DiffFileSummary {
    DiffFileSummary {
        path: path.to_owned(),
        additions: counts.map(|(added, _)| added),
        deletions: counts.map(|(_, removed)| removed),
        staged: false,
        unstaged: false,
        untracked: false,
        viewed: false,
    }
}

pub(in crate::screens::workspace) fn files(scope: &WorkspaceChangeScope) -> Vec<DiffFileSummary> {
    match scope {
        WorkspaceChangeScope::All => vec![
            file(CURVE, None),
            file(BIG, Some((6000, 6000))),
            file(TABLE, Some((3, 3))),
            file(RENAMED, Some((0, 0))),
            file(RETRY, Some((4, 3))),
        ],
        WorkspaceChangeScope::Uncommitted => vec![
            DiffFileSummary {
                untracked: true,
                ..file("NOTES.md", Some((3, 0)))
            },
            DiffFileSummary {
                staged: true,
                unstaged: true,
                ..file(RETRY, Some((1, 1)))
            },
        ],
        WorkspaceChangeScope::Commit { .. } => vec![file(RETRY, Some((4, 3)))],
    }
}

/// The part of a multi-file diff that is about `path`.
pub(in crate::screens::workspace) fn section(diff: &str, path: &str) -> String {
    diff.split("diff --git ")
        .find(|section| section.contains(&format!(" b/{path}\n")))
        .map(|section| format!("diff --git {section}"))
        .unwrap()
}

/// A long file changed in three places, so the lines between fold.
pub(in crate::screens::workspace) fn folded_diff() -> String {
    let mut diff = format!("diff --git a/{TABLE} b/{TABLE}\n--- a/{TABLE}\n+++ b/{TABLE}\n");
    for start in [40, 180, 420] {
        writeln!(diff, "@@ -{start},7 +{start},7 @@ fn row_{start}() {{").unwrap();
        for line in start..start + 3 {
            writeln!(diff, "     let cell_{line} = table.cell({line});").unwrap();
        }
        writeln!(diff, "-    let total = cells.iter().sum::<u32>();").unwrap();
        writeln!(diff, "+    let total = cells.iter().copied().sum::<u64>();").unwrap();
        for line in start + 4..start + 7 {
            writeln!(diff, "     let cell_{line} = table.cell({line});").unwrap();
        }
    }
    diff
}

pub(in crate::screens::workspace) fn diff_for(path: Option<&str>) -> String {
    match path {
        Some(RETRY) => SMALL.to_owned(),
        Some(TABLE) => folded_diff(),
        Some(BIG) => TRUNCATED.to_owned(),
        Some(CURVE) => section(MIXED, CURVE),
        Some(RENAMED) => section(MIXED, RENAMED),
        _ => String::new(),
    }
}

pub(in crate::screens::workspace) fn daemon() -> FakeDaemon {
    // The panes' own daemon (chats, the terminal dock), which also answers
    // about changes and diffs.
    let daemon = super::daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceChanges { workspace, scope } => {
            Some(ArchcarResponse::WorkspaceChanges {
                workspace: workspace.clone(),
                scope: scope.clone(),
                files: files(scope),
            })
        }
        ArchcarRequest::GetRecentCommits { workspace, .. } => Some(ArchcarResponse::RecentCommits {
            workspace: workspace.clone(),
            log: RECENT_COMMITS.to_owned(),
        }),
        ArchcarRequest::GetWorkspaceDiff {
            workspace, path, ..
        } => Some(ArchcarResponse::WorkspaceDiff {
            workspace: workspace.clone(),
            diff: diff_for(path.as_deref()),
        }),
        ArchcarRequest::GetCommitDiff {
            workspace, commit, ..
        } => Some(ArchcarResponse::CommitDiff {
            workspace: workspace.clone(),
            commit: commit.clone(),
            diff: COMMIT_SHOW.to_owned(),
        }),
        ArchcarRequest::ListReviewComments { workspace, .. } => Some(ArchcarResponse::ReviewComments {
            workspace: workspace.clone(),
            comments: Vec::new(),
        }),
        ArchcarRequest::ReadWorkspaceFile { workspace, path } => {
            Some(ArchcarResponse::WorkspaceFileContent {
                workspace: workspace.clone(),
                path: path.clone(),
                content: "one\ntwo\nthree\n".to_owned(),
            })
        }
        _ => None,
    });
    daemon
}

pub(in crate::screens::workspace) fn start(light: bool) -> Harness {
    let builder = Harness::builder().daemon(daemon()).route(Route::Workspace {
        name: WORKSPACE.to_owned(),
    });
    if light {
        builder.light().start()
    } else {
        builder.start()
    }
}

pub(in crate::screens::workspace) fn open(app: &mut Harness, path: &str) {
    app.click(&format!("change-{path}"));
}

pub(in crate::screens::workspace) fn asked(app: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    app.daemon
        .requests()
        .iter()
        .filter(|request| wanted(request))
        .count()
}

pub(in crate::screens::workspace) fn scope_requests(app: &Harness, scope: &WorkspaceChangeScope) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetWorkspaceChanges { scope: asked, .. } if asked == scope)
    })
}

pub(in crate::screens::workspace) fn commit_scope() -> WorkspaceChangeScope {
    WorkspaceChangeScope::Commit {
        sha: "c7fec7f".to_owned(),
    }
}


#[test]
fn changes_lists_files_with_labelled_counts() {
    let mut app = start(false);
    let tree = app.dump_tree("changes");
    let list = tree.find("changes-list").unwrap();
    assert_eq!(list.role, "list");
    assert_eq!(list.name.as_deref(), Some(copy::FILES));

    let row = tree.find(&format!("change-{RETRY}")).unwrap();
    assert!(row.can("click"));
    assert_eq!(
        row.description.as_deref(),
        Some("src/retry.rs, 4 added, 3 removed"),
        "counts are spoken as words, not as coloured numbers"
    );
    let binary = tree.find(&format!("change-{CURVE}")).unwrap();
    assert_eq!(
        binary.description.as_deref(),
        Some("assets/curve.png, binary")
    );
    assert!(app.has_text("+4") && app.has_text("\u{2212}3"));
    assert!(app.has_text(&copy::file_count(5)));
    assert_eq!(
        app.state().screens.workspace.changes.listed_count(WORKSPACE),
        Some(5)
    );
    assert!(!app.has("diff-viewer") && !app.has("file-tab"), "nothing is open yet");
    app.assert_accessible();
    app.snapshot("changes-all-dark");
    start(true).snapshot("changes-all-light");
}

#[test]
fn git_activity_rereads_in_place() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let diffs = |app: &Harness| {
        asked(app, |request| {
            matches!(request, ArchcarRequest::GetWorkspaceDiff { .. })
        })
    };
    let (lists, shown) = (scope_requests(&app, &WorkspaceChangeScope::All), diffs(&app));
    app.daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceChanges { workspace, scope } => {
            Some(ArchcarResponse::WorkspaceChanges {
                workspace: workspace.clone(),
                scope: scope.clone(),
                files: vec![file(RETRY, Some((9, 9)))],
            })
        }
        _ => None,
    });
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert_eq!(scope_requests(&app, &WorkspaceChangeScope::All), lists + 1);
    assert_eq!(diffs(&app), shown + 1);
    assert_eq!(
        app.state().screens.workspace.changes.listed_count(WORKSPACE),
        Some(1)
    );
    assert!(app.has_text("+9"));

    // Another workspace's activity is not ours to read.
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: "sidebar-polish".to_owned(),
    });
    assert_eq!(scope_requests(&app, &WorkspaceChangeScope::All), lists + 1);
}

#[test]
fn a_renamed_workspace_keeps_its_panel() {
    let mut app = start(false);
    open(&mut app, RETRY);
    app.daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == WORKSPACE {
                workspace.name = "payments-retry-v2".to_owned();
            }
        }
    });
    app.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: WORKSPACE.to_owned(),
        new_name: "payments-retry-v2".to_owned(),
    });
    let state = &app.state().screens.workspace;
    assert_eq!(state.changes.listed_count("payments-retry-v2"), Some(5));
    assert!(
        state
            .diff_viewer
            .viewer("payments-retry-v2")
            .open_file()
            .is_some()
    );
    assert!(app.has("diff"));
}

#[test]
fn a_gap_in_events_rereads_what_is_on_screen() {
    let mut app = start(false);
    open(&mut app, RETRY);
    let diffs = |app: &Harness| {
        asked(app, |request| {
            matches!(request, ArchcarRequest::GetWorkspaceDiff { .. })
        })
    };
    let (lists, shown) = (scope_requests(&app, &WorkspaceChangeScope::All), diffs(&app));
    app.dispatch(crate::update::Msg::Resync);
    assert_eq!(scope_requests(&app, &WorkspaceChangeScope::All), lists + 1);
    assert_eq!(diffs(&app), shown + 1);
}

#[test]
fn another_workspaces_diff_never_shows_through() {
    let mut app = start(false);
    open(&mut app, CURVE);
    assert!(app.has_text(diff_copy::BINARY_FILE));
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: "sidebar-polish".to_owned(),
    }));
    open(&mut app, RENAMED);
    assert!(app.has_text(diff_copy::MOVED_UNCHANGED));
    assert!(!app.has_text(diff_copy::BINARY_FILE));
}
