//! What the Electron Changes panel did that no other test here drives
//! (`docs/rune/parity/04-panels.md`, section 4): what it asks the daemon for
//! at first, the scope a row opens in, each empty scope's words, the tab's
//! badge, and what a refresh reads again.

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRequest, ArchcarResponse, WorkspaceChangeScope,
};

use crate::screens::workspace::Fetch;
use crate::screens::workspace::changes::{self, Msg};
use crate::screens::workspace::tests::review::{
    RETRY, WORKSPACE, asked, commit_scope, scope_requests, start,
};
use crate::state::Route;
use crate::strings::{changes as copy, workbench as workbench_copy};
use crate::testing::Harness;

const OTHER_WORKSPACE: &str = "sidebar-polish";

fn choose(app: &mut Harness, scope: WorkspaceChangeScope) {
    app.change(move |state| {
        changes::update(
            state,
            Msg::ChooseScope {
                workspace: WORKSPACE.to_owned(),
                scope,
            },
        );
    });
}

fn git_changed(app: &mut Harness) {
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
}

fn commit_reads(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetRecentCommits { .. })
    })
}

fn offered(app: &Harness) -> Vec<String> {
    let panel = app.state().screens.workspace.changes.panel(WORKSPACE);
    panel.commits.iter().map(|commit| commit.sha.clone()).collect()
}

/// What the Changes tab is called, badge and all.
fn tab_name(app: &Harness) -> Option<String> {
    app.tree().find("tab-changes").and_then(|tab| tab.name.clone())
}

#[test]
fn the_panel_starts_on_all_changes_and_asks_for_fifteen_commits() {
    let app = start(false);
    let panel = app.state().screens.workspace.changes.panel(WORKSPACE);
    assert_eq!(panel.scope, WorkspaceChangeScope::All);
    assert!(scope_requests(&app, &WorkspaceChangeScope::All) >= 1);
    assert_eq!(scope_requests(&app, &WorkspaceChangeScope::Uncommitted), 0);
    assert_eq!(scope_requests(&app, &commit_scope()), 0);
    let fifteen = asked(&app, |request| {
        matches!(
            request,
            ArchcarRequest::GetRecentCommits { workspace, limit: Some(15) } if workspace == WORKSPACE
        )
    });
    assert!(fifteen >= 1);
    assert_eq!(commit_reads(&app), fifteen, "every read asks for fifteen");
    assert_eq!(offered(&app), ["e15484e", "3f522cc", "c7fec7f", "6751272"]);
}

#[test]
fn a_row_opens_its_file_in_the_scope_the_list_is_on() {
    let mut app = start(false);
    for scope in [WorkspaceChangeScope::Uncommitted, commit_scope()] {
        choose(&mut app, scope.clone());
        app.click(&format!("change-{RETRY}"));
        let viewer = app.state().screens.workspace.diff_viewer.viewer(WORKSPACE);
        assert_eq!(viewer.open_file(), Some((RETRY, &scope)));
        let read = asked(&app, |request| {
            matches!(
                request,
                ArchcarRequest::GetWorkspaceDiff { path, scope: asked, .. }
                    if path.as_deref() == Some(RETRY) && *asked == scope
            )
        });
        assert_eq!(read, 1, "{scope:?}");
        let tree = app.tree();
        let row = tree.find(&format!("change-{RETRY}")).expect("the file's row");
        assert!(row.has_state("selected"), "{scope:?}");
    }
}

#[test]
fn choosing_the_scope_already_on_show_reads_nothing() {
    let mut app = start(false);
    let before = scope_requests(&app, &WorkspaceChangeScope::All);
    choose(&mut app, WorkspaceChangeScope::All);
    assert_eq!(scope_requests(&app, &WorkspaceChangeScope::All), before);
    let panel = app.state().screens.workspace.changes.panel(WORKSPACE);
    assert!(panel.files.ready().is_some(), "the list did not go back to loading");
}

#[test]
fn the_list_says_it_is_loading_while_a_scope_is_read() {
    let mut app = start(false);
    app.change(|state| {
        state.screens.workspace.changes.panel_mut(WORKSPACE).files = Fetch::Loading;
    });
    assert!(app.has("changes-loading"), "have {:?}", app.keys());
    assert!(app.has_text(copy::LOADING));
    assert!(!app.has("changes-list"));
    assert!(!app.has("changes-count"));
    assert!(app.has("changes-scope-trigger"), "the scope can still be changed");
}

#[test]
fn each_empty_scope_says_what_is_empty() {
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
    git_changed(&mut app);
    assert!(app.has("changes-empty"), "have {:?}", app.keys());
    assert!(app.has_text(copy::NONE_ON_BRANCH));

    choose(&mut app, commit_scope());
    assert!(app.has_text(copy::NONE_IN_COMMIT));
    assert!(!app.has_text(copy::NONE_ON_BRANCH));
    assert!(app.has("changes-open-commit"), "the commit can still be opened whole");
}

#[test]
fn git_activity_reads_the_recent_commits_again() {
    let mut app = start(false);
    app.daemon.respond(|request| match request {
        ArchcarRequest::GetRecentCommits { workspace, .. } => Some(ArchcarResponse::RecentCommits {
            workspace: workspace.clone(),
            log: "abc1234 A newer commit\nc7fec7f Add jitter to retry backoff\n".to_owned(),
        }),
        _ => None,
    });
    let before = commit_reads(&app);
    git_changed(&mut app);
    assert_eq!(commit_reads(&app), before + 1);
    assert_eq!(offered(&app), ["abc1234", "c7fec7f"]);

    // A read that fails keeps the commits already offered.
    app.daemon.respond(|request| match request {
        ArchcarRequest::GetRecentCommits { .. } => Some(ArchcarResponse::Error {
            message: "git is busy".to_owned(),
        }),
        _ => None,
    });
    app.dispatch(crate::update::Msg::Resync);
    assert!(commit_reads(&app) > before + 1, "a gap in events reads them again too");
    assert_eq!(offered(&app), ["abc1234", "c7fec7f"]);
}

#[test]
fn a_workspace_keeps_its_scope_while_another_is_on_screen() {
    let mut app = start(false);
    choose(&mut app, WorkspaceChangeScope::Uncommitted);
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: OTHER_WORKSPACE.to_owned(),
    }));
    let other = app.state().screens.workspace.changes.panel(OTHER_WORKSPACE);
    assert_eq!(other.scope, WorkspaceChangeScope::All, "each workspace has its own");

    let before = scope_requests(&app, &WorkspaceChangeScope::Uncommitted);
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    let panel = app.state().screens.workspace.changes.panel(WORKSPACE);
    assert_eq!(panel.scope, WorkspaceChangeScope::Uncommitted);
    assert!(
        scope_requests(&app, &WorkspaceChangeScope::Uncommitted) > before,
        "coming back reads the list again, in the scope it was left on"
    );
}

#[test]
fn the_changes_tab_counts_the_files_listed_in_the_scope_on_show() {
    let mut app = start(false);
    // The workspace's row says four files changed; the list has five.
    assert_eq!(
        app.state().screens.workspace.changes.listed_count(WORKSPACE),
        Some(5)
    );
    assert_eq!(
        tab_name(&app),
        Some(workbench_copy::tab_with_badge(workbench_copy::CHANGES, "5")),
        "the badge agrees with the list under it"
    );

    choose(&mut app, WorkspaceChangeScope::Uncommitted);
    assert_eq!(
        tab_name(&app),
        Some(workbench_copy::tab_with_badge(workbench_copy::CHANGES, "2"))
    );
    choose(&mut app, commit_scope());
    assert_eq!(
        tab_name(&app),
        Some(workbench_copy::tab_with_badge(workbench_copy::CHANGES, "1"))
    );
}
