//! The workspace screen against a fake daemon that answers with diffs
//! recorded from git (`domain/patch/fixtures`). The helpers here also serve
//! the Changes panel's and the diff viewer's own tests.

use std::fmt::Write as _;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use archductor_core::workspace::DiffFileSummary;

use crate::state::Route;
use crate::strings::{changes as copy, diff as diff_copy, diff_viewer as viewer_copy};
use crate::testing::{FakeDaemon, Harness, fixtures};

pub(super) const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;
pub(super) const SMALL: &str = include_str!("../../domain/patch/fixtures/small.diff");
pub(super) const MIXED: &str = include_str!("../../domain/patch/fixtures/mixed.diff");
pub(super) const COMMIT_SHOW: &str = include_str!("../../domain/patch/fixtures/commit_show.diff");
pub(super) const TRUNCATED: &str = include_str!("../../domain/patch/fixtures/truncated.diff");
pub(super) const RECENT_COMMITS: &str = include_str!("../../domain/patch/fixtures/recent_commits.log");

pub(super) const RETRY: &str = "src/retry.rs";
pub(super) const TABLE: &str = "generated/table.rs";
pub(super) const BIG: &str = "big.txt";
pub(super) const CURVE: &str = "assets/curve.png";
pub(super) const RENAMED: &str = "src/new_name.rs";

pub(super) fn file(path: &str, counts: Option<(usize, usize)>) -> DiffFileSummary {
    DiffFileSummary {
        path: path.to_owned(),
        additions: counts.map(|(added, _)| added),
        deletions: counts.map(|(_, removed)| removed),
        staged: false,
        unstaged: false,
        untracked: false,
    }
}

pub(super) fn files(scope: &WorkspaceChangeScope) -> Vec<DiffFileSummary> {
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
pub(super) fn section(diff: &str, path: &str) -> String {
    diff.split("diff --git ")
        .find(|section| section.contains(&format!(" b/{path}\n")))
        .map(|section| format!("diff --git {section}"))
        .unwrap()
}

/// A long file changed in three places, so the lines between fold.
pub(super) fn folded_diff() -> String {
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

pub(super) fn diff_for(path: Option<&str>) -> String {
    match path {
        Some(RETRY) => SMALL.to_owned(),
        Some(TABLE) => folded_diff(),
        Some(BIG) => TRUNCATED.to_owned(),
        Some(CURVE) => section(MIXED, CURVE),
        Some(RENAMED) => section(MIXED, RENAMED),
        _ => String::new(),
    }
}

pub(super) fn daemon() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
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

pub(super) fn start(light: bool) -> Harness {
    let builder = Harness::builder().daemon(daemon()).route(Route::Workspace {
        name: WORKSPACE.to_owned(),
    });
    if light {
        builder.light().start()
    } else {
        builder.start()
    }
}

pub(super) fn open(app: &mut Harness, path: &str) {
    app.click(&format!("change-{path}"));
}

pub(super) fn asked(app: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    app.daemon
        .requests()
        .iter()
        .filter(|request| wanted(request))
        .count()
}

pub(super) fn scope_requests(app: &Harness, scope: &WorkspaceChangeScope) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetWorkspaceChanges { scope: asked, .. } if asked == scope)
    })
}

pub(super) fn commit_scope() -> WorkspaceChangeScope {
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
    assert!(app.has("diff-viewer-empty"));
    assert!(app.has_text(viewer_copy::NOTHING_OPEN));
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

/// The terminal dock: pictures, and the element tree as assistive
/// technology reads it.
mod dock {
    use crate::screens::workspace::terminal::tests::{Shell, open_terminal};
    use crate::strings::terminal as copy;
    use crate::testing::Harness;

    /// Draw the same state in both themes.
    fn pictures(name: &str, shell: &Shell, arrange: impl Fn(&mut Harness)) {
        let mut dark = shell.open();
        arrange(&mut dark);
        assert!(dark.snapshot(&format!("terminal-dock-{name}-dark")).exists());
        dark.assert_accessible();
        let mut light = shell.builder().light().start();
        arrange(&mut light);
        assert!(light.snapshot(&format!("terminal-dock-{name}-light")).exists());
        light.assert_accessible();
    }

    #[test]
    fn renders_collapsed() {
        pictures("collapsed", &Shell::new(), |harness| harness.click("dock-toggle"));
    }

    #[test]
    fn renders_the_setup_console() {
        pictures("setup", &Shell::new(), |_| {});
    }

    #[test]
    fn renders_the_run_console_while_running() {
        pictures("run-running", &Shell::new().running(true), |harness| {
            harness.click("dock-tab-run");
        });
    }

    #[test]
    fn renders_a_terminal_with_output() {
        pictures("terminal", &Shell::new(), |harness| {
            open_terminal(harness, 70);
            harness.focus("terminal-0");
        });
    }

    #[test]
    fn renders_six_terminals() {
        pictures("six-terminals", &Shell::new(), |harness| {
            for session in 70..76 {
                open_terminal(harness, session);
            }
        });
    }

    #[test]
    fn renders_the_close_question() {
        pictures("close-question", &Shell::new(), |harness| {
            open_terminal(harness, 70);
            harness.click("dock-close-terminal-0");
        });
    }

    #[test]
    fn the_dock_is_a_tab_list_with_labelled_terminals() {
        let shell = Shell::new();
        let mut harness = shell.open();
        open_terminal(&mut harness, 70);
        open_terminal(&mut harness, 71);
        let tree = harness.dump_tree("terminal-dock");
        let dock = tree.find("terminal-dock").unwrap();
        assert_eq!(dock.name.as_deref(), Some(copy::DOCK));
        let tabs = dock.find("dock-tabs-tablist").unwrap();
        assert_eq!(tabs.role, "tab-list");
        assert_eq!(tabs.name.as_deref(), Some(copy::TABS));
        for (key, name) in [
            ("dock-tab-setup", "Setup"),
            ("dock-tab-run", "Run"),
            ("dock-tab-terminal-0", "Terminal 1"),
            ("dock-tab-terminal-1", "Terminal 2"),
        ] {
            let tab = tabs.find(key).unwrap();
            assert_eq!(tab.role, "tab", "{key}");
            assert_eq!(tab.name.as_deref(), Some(name));
        }
        assert!(tabs.find("dock-tab-terminal-1").unwrap().has_state("selected"));
        assert!(!tabs.find("dock-tab-setup").unwrap().has_state("selected"));
        let close = dock.find("dock-close-terminal-1").unwrap();
        assert_eq!(close.name.as_deref(), Some("Close terminal 2"));
        let screen = dock.find("terminal-1").unwrap();
        assert_eq!(screen.role, "terminal");
        assert_eq!(screen.name.as_deref(), Some("Terminal 2"));
        assert_eq!(screen.description.as_deref(), Some(copy::LEAVE_HINT));
        harness.assert_accessible();
    }
}
