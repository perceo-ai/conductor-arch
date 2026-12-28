//! The Files panel and the file tab against a fake daemon holding a small
//! repository.
//! The helpers here also serve the Files panel's and the file tab's tests.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::workspace::ReviewComment;

use crate::screens::workspace::workbench::{self, model::PanelId};
use crate::state::Route;
use crate::strings::files as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

pub(super) const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;
pub(super) const OTHER_WORKSPACE: &str = "sidebar-polish";

pub(super) const RETRY: &str = "src/retry.rs";
pub(super) const README: &str = "README.md";
pub(super) const LOGO: &str = "assets/logo.png";
pub(super) const DUMP: &str = "data/dump.sql";
pub(super) const LEGACY: &str = "notes/latin1.txt";

const RETRY_TEXT: &str = "\
use std::time::Duration;

/// How long to wait before trying a payment again.
pub fn backoff(attempt: u32) -> Duration {
    let seconds = 2_u64.saturating_pow(attempt).min(60);
    Duration::from_secs(seconds)
}
";

const README_TEXT: &str = "\
# Payments retry

Retries a failed payment with **exponential backoff**.

- Waits `2^n` seconds, up to a minute.
- Gives up after five attempts.

See [the retry module](src/retry.rs) or [the docs](https://example.com/docs).

```rust
let wait = backoff(3);
```
";

const RETRY_DIFF: &str = "\
diff --git a/src/retry.rs b/src/retry.rs
--- a/src/retry.rs
+++ b/src/retry.rs
@@ -3,5 +3,5 @@ use std::time::Duration;
 /// How long to wait before trying a payment again.
 pub fn backoff(attempt: u32) -> Duration {
-    let seconds = 2_u64.pow(attempt);
+    let seconds = 2_u64.saturating_pow(attempt).min(60);
     Duration::from_secs(seconds)
 }
";

/// The files the fake workspace holds, and what was last written to each.
#[derive(Clone, Default)]
pub(super) struct Disk {
    files: Arc<Mutex<BTreeMap<String, String>>>,
}

impl Disk {
    pub(super) fn read(&self, path: &str) -> Option<String> {
        self.lock().get(path).cloned()
    }

    /// Change a file behind the app's back, as an agent does.
    pub(super) fn write(&self, path: &str, content: &str) {
        self.lock().insert(path.to_owned(), content.to_owned());
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(super) fn listing() -> Vec<String> {
    [
        ".gitignore",
        "Cargo.toml",
        README,
        LOGO,
        DUMP,
        "docs/guide.md",
        LEGACY,
        "src/lib.rs",
        RETRY,
        "src/ui/button.tsx",
        "src/ui/theme.css",
    ]
    .map(str::to_owned)
    .to_vec()
}

pub(super) fn comment(id: i64, path: &str, line: Option<i64>, body: &str, status: &str) -> ReviewComment {
    ReviewComment {
        id,
        workspace_id: 1,
        file_path: path.to_owned(),
        line_number: line,
        end_line: None,
        body: body.to_owned(),
        status: status.to_owned(),
        github_thread_id: None,
        created_at: "1766400000".to_owned(),
        updated_at: "1766400000".to_owned(),
    }
}

fn refusal(path: &str) -> Option<String> {
    match path {
        LOGO => Some(format!("binary file cannot be edited: {path}")),
        DUMP => Some("file too large to edit (3145728 bytes)".to_owned()),
        LEGACY => Some(format!("file is not valid UTF-8: {path}")),
        _ => None,
    }
}

/// A daemon serving the fixture inventory and, for every workspace, the same
/// small repository. Writes land on the returned [`Disk`].
pub(super) fn daemon() -> (FakeDaemon, Disk) {
    let disk = Disk::default();
    disk.write(RETRY, RETRY_TEXT);
    disk.write(README, README_TEXT);
    disk.write("src/lib.rs", "pub mod retry;\n");
    let comments = Arc::new(Mutex::new(vec![
        comment(1, RETRY, Some(5), "Cap this so a long outage cannot overflow.", "resolved"),
        comment(2, RETRY, None, "Worth a test for attempt zero.", "open"),
        comment(3, README, Some(3), "Say how many attempts.", "open"),
    ]));
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let served = disk.clone();
    daemon.respond(move |request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: listing(),
        }),
        ArchcarRequest::ReadWorkspaceFile { workspace, path } => {
            let message = refusal(path).or_else(|| match served.read(path) {
                Some(_) => None,
                None => Some(format!("not a file: {path}")),
            });
            Some(match message {
                Some(message) => ArchcarResponse::Error { message },
                None => ArchcarResponse::WorkspaceFileContent {
                    workspace: workspace.clone(),
                    path: path.clone(),
                    content: served.read(path).unwrap_or_default(),
                },
            })
        }
        ArchcarRequest::WriteWorkspaceFile {
            workspace,
            path,
            content,
        } => {
            served.write(path, content);
            Some(ArchcarResponse::WorkspaceFileWritten {
                workspace: workspace.clone(),
                path: path.clone(),
            })
        }
        ArchcarRequest::GetWorkspaceDiff {
            workspace, path, ..
        } => Some(ArchcarResponse::WorkspaceDiff {
            workspace: workspace.clone(),
            diff: if path.as_deref() == Some(RETRY) {
                RETRY_DIFF.to_owned()
            } else {
                String::new()
            },
        }),
        ArchcarRequest::ListReviewComments { workspace, .. } => Some(ArchcarResponse::ReviewComments {
            workspace: workspace.clone(),
            comments: comments.lock().unwrap_or_else(PoisonError::into_inner).clone(),
        }),
        ArchcarRequest::AddReviewComment {
            file_path,
            line_number,
            end_line,
            body,
            ..
        } => {
            let mut comments = comments.lock().unwrap_or_else(PoisonError::into_inner);
            let id = i64::try_from(comments.len()).unwrap() + 1;
            let mut added = comment(id, file_path, *line_number, body, "open");
            added.end_line = *end_line;
            comments.push(added.clone());
            Some(ArchcarResponse::ReviewCommentAdded { comment: added })
        }
        ArchcarRequest::ResolveReviewComment { comment_id, .. } => {
            let mut comments = comments.lock().unwrap_or_else(PoisonError::into_inner);
            let comment = comments.iter_mut().find(|have| have.id == *comment_id);
            comment.unwrap().status = "resolved".to_owned();
            Some(ArchcarResponse::Ack)
        }
        _ => None,
    });
    (daemon, disk)
}

pub(super) fn start_with(light: bool) -> (Harness, Disk) {
    let (daemon, disk) = daemon();
    let builder = Harness::builder().daemon(daemon).route(Route::Workspace {
        name: WORKSPACE.to_owned(),
    });
    let mut harness = if light {
        builder.light().start()
    } else {
        builder.start()
    };
    // The terminal dock is not this package's: fold it away.
    harness.click("dock-toggle");
    // Files shares its group with Changes, which is the tab on show.
    harness.change(|app| workbench::update(app, workbench::Msg::Activate(PanelId::Files)));
    (harness, disk)
}

pub(super) fn start() -> (Harness, Disk) {
    start_with(false)
}

/// The key of a row in the Files tree: the kit keys each row by its path.
pub(super) fn row(path: &str) -> String {
    path.to_owned()
}

/// Open a file the way a person does: unfold its folders, press its row.
pub(super) fn open(app: &mut Harness, path: &str) {
    let mut folder = String::new();
    let parts: Vec<&str> = path.split('/').collect();
    for part in &parts[..parts.len() - 1] {
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str(part);
        let open = app
            .state()
            .screens
            .workspace
            .files
            .listing(WORKSPACE)
            .tree
            .is_expanded(&folder);
        if !open {
            app.click(&row(&folder));
        }
    }
    app.click(&row(path));
}

pub(super) fn asked(app: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    app.daemon
        .requests()
        .iter()
        .filter(|request| wanted(request))
        .count()
}

fn lists(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::ListWorkspaceFiles { .. })
    })
}

#[test]
fn the_workspace_shows_its_files_beside_an_empty_file_tab() {
    let (mut app, _) = start();
    let tree = app.dump_tree("workspace-files");
    assert!(tree.find("files-panel").is_some());
    assert!(!app.has("file-tab"));
    assert!(app.has_text(copy::PANEL));
    app.assert_accessible();
    app.snapshot("workspace-files-dark");
    start_with(true).0.snapshot("workspace-files-light");
}

#[test]
fn file_activity_rereads_the_list_only_for_the_workspace_on_screen() {
    let (mut app, _) = start();
    let before = lists(&app);
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert_eq!(lists(&app), before + 1);

    // Another workspace's activity is not ours to read, and one never shown
    // has nothing to refresh.
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: OTHER_WORKSPACE.to_owned(),
    });
    assert_eq!(lists(&app), before + 1);

    // A workspace that was shown and then left is read again on return.
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: OTHER_WORKSPACE.to_owned(),
    }));
    let shown = lists(&app);
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert_eq!(lists(&app), shown, "not while it is off screen");
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    assert_eq!(lists(&app), shown + 1);
}

/// An agent at work moves files every second. A list nobody is looking at
/// is read once, when somebody looks.
#[test]
fn file_activity_behind_another_tab_waits_until_the_list_is_shown() {
    let (mut app, _) = start();
    let changed = |app: &mut Harness| {
        for _ in 0..5 {
            app.emit(ArchcarEvent::WorkspaceGitChanged {
                workspace: WORKSPACE.to_owned(),
            });
        }
    };
    let show = |app: &mut Harness, panel| {
        app.change(move |state| workbench::update(state, workbench::Msg::Activate(panel)));
    };

    show(&mut app, PanelId::Changes);
    let before = lists(&app);
    changed(&mut app);
    assert_eq!(lists(&app), before, "the tab in front is another one");
    show(&mut app, PanelId::Files);
    assert_eq!(lists(&app), before + 1);
    show(&mut app, PanelId::Changes);
    show(&mut app, PanelId::Files);
    assert_eq!(lists(&app), before + 1, "nothing changed in between");

    let fold = |app: &mut Harness, collapsed| {
        app.change(move |state| {
            let layout = &workbench::active(state).layout;
            let leaf = layout.leaf_of(PanelId::Files).expect("a group with Files").id.clone();
            workbench::update(state, workbench::Msg::Collapse { leaf, collapsed });
        });
    };
    fold(&mut app, true);
    changed(&mut app);
    assert_eq!(lists(&app), before + 1, "its group is folded");
    fold(&mut app, false);
    assert_eq!(lists(&app), before + 2);
}

#[test]
fn the_palette_reads_a_list_that_went_out_of_date_behind_another_tab() {
    let (mut app, _) = start();
    app.change(|state| {
        workbench::update(state, workbench::Msg::Activate(PanelId::Changes));
    });
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    let before = lists(&app);
    let palette = |app: &mut Harness| app.change_with(crate::shell::palette::toggle);
    palette(&mut app);
    assert_eq!(lists(&app), before + 1);
    palette(&mut app);
    palette(&mut app);
    assert_eq!(lists(&app), before + 1, "nothing changed since");
}

#[test]
fn changes_during_a_read_ask_for_one_more_read_after_it() {
    let (mut app, _) = start();
    let reading = |app: &mut Harness, on| {
        app.change(move |state| {
            state.screens.workspace.files.listing_mut(WORKSPACE).reading = on;
        });
    };
    let before = lists(&app);
    reading(&mut app, true);
    for _ in 0..5 {
        app.emit(ArchcarEvent::WorkspaceGitChanged {
            workspace: WORKSPACE.to_owned(),
        });
    }
    assert_eq!(lists(&app), before, "one read at a time");
    reading(&mut app, false);
    assert_eq!(lists(&app), before + 1);
}

#[test]
fn a_gap_in_events_rereads_what_is_on_screen() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    let before = lists(&app);
    let diffs = |app: &Harness| {
        asked(app, |request| {
            matches!(request, ArchcarRequest::GetWorkspaceDiff { .. })
        })
    };
    let shown = diffs(&app);
    app.dispatch(crate::update::Msg::Resync);
    assert_eq!(lists(&app), before + 1);
    assert_eq!(diffs(&app), shown + 1);
}

#[test]
fn a_renamed_workspace_keeps_its_open_file_and_folders() {
    let (mut app, _) = start();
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
    assert!(state.files.listing("payments-retry-v2").tree.is_expanded("src"));
    let tab = state.file_tab.tab("payments-retry-v2");
    assert_eq!(tab.open.as_ref().map(|file| file.path.as_str()), Some(RETRY));
    assert!(app.has("file-tab"));
}

#[test]
fn each_workspace_keeps_its_own_file() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    app.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: OTHER_WORKSPACE.to_owned(),
    }));
    assert!(!app.has("file-tab"), "nothing was opened here");
    app.dispatch(crate::update::Msg::Back);
    assert!(app.has_text(RETRY));
}
