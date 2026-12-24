//! Putting the panes back: after a restart, after a switch of machine, and
//! when the daemon takes its time.

use std::path::{Path, PathBuf};

use archductor_core::archcar::protocol::ArchcarRequest;

use super::{LOGS, PAYMENTS, POLISH, daemon, panes, route, split, workspace};
use crate::daemon::DaemonId;
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::{Msg, Restore, update};
use crate::settings::{PrefsStore, SplitDirection};
use crate::state::Route;
use crate::testing::{FakeDaemon, Harness};
use crate::update::{Msg as ShellMsg, flush_prefs};

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "archductor-rune-panes-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("prefs.json")
}

/// The app keeping preferences in `path`. Starting a second one on the same
/// path is a restart.
fn app_on(path: &Path, daemon: &FakeDaemon) -> Harness {
    Harness::builder()
        .daemon(daemon.clone())
        .prefs(PrefsStore::file_without_timer(path.to_owned()))
        .start()
}

fn quit(mut app: Harness) {
    app.change(flush_prefs);
}

/// Open two workspaces stacked, pick a chat in the first, and quit.
fn leave_a_split_open(path: &Path, daemon: &FakeDaemon) {
    let mut app = app_on(path, daemon);
    app.dispatch(ShellMsg::Navigate(workspace(PAYMENTS)));
    split(&mut app, POLISH, SplitDirection::Down);
    let (first, chat) = (WorkspaceId(1), ChatId(12));
    app.change(|state| update(state, Msg::SelectChat { workspace: first, chat }));
    app.change(|state| update(state, Msg::FocusPane(0)));
    quit(app);
}

#[test]
fn a_restart_brings_back_the_panes_and_the_chat_each_was_on() {
    let path = scratch("restart");
    let daemon = daemon();
    leave_a_split_open(&path, &daemon);

    let mut app = app_on(&path, &daemon);
    assert_eq!(panes(&app), (vec![1, 2], 0));
    assert_eq!(route(&app), Some(PAYMENTS), "it reopens where it was closed");
    assert!(!app.state().nav.can_go_back(), "that is where history starts");
    assert!(app.has_text("Flaky test"), "the chat that was picked");
    assert!(app.has_text("Row spacing"));
    assert!(app.has("pane-panels-1"), "focus is where it was");
    assert!(app.snapshot("workspace-restored").exists());
}

#[test]
fn a_workspace_that_no_longer_exists_is_dropped_on_restore() {
    let path = scratch("gone");
    let daemon = daemon();
    leave_a_split_open(&path, &daemon);
    daemon.update_inventory(|inventory| {
        inventory.workspaces.retain(|workspace| workspace.name != PAYMENTS);
    });

    let app = app_on(&path, &daemon);
    assert_eq!(panes(&app), (vec![2], 0), "the one that is left has focus");
    assert_eq!(route(&app), Some(POLISH));
    assert!(!app.has("pane-1"));
}

#[test]
fn nothing_left_to_restore_opens_on_the_dashboard() {
    let path = scratch("all-gone");
    let daemon = daemon();
    leave_a_split_open(&path, &daemon);
    daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            workspace.status = "archived".to_owned();
        }
    });
    let app = app_on(&path, &daemon);
    assert_eq!(panes(&app), (vec![], 0));
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
}

#[test]
fn a_chat_closed_meanwhile_is_not_restored() {
    let path = scratch("chat-closed");
    let daemon = daemon();
    leave_a_split_open(&path, &daemon);
    // Chat 12 is gone when the app comes back.
    daemon.respond(|request| match request {
        archductor_core::archcar::protocol::ArchcarRequest::ListChatThreads { workspace }
            if workspace == PAYMENTS =>
        {
            Some(
                archductor_core::archcar::protocol::ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: vec![super::thread(11, "Retry with backoff")],
                },
            )
        }
        _ => None,
    });
    let app = app_on(&path, &daemon);
    assert!(app.has_text("Retry with backoff"), "it falls back to the first");
    let remembered = &app.state().prefs.view(&DaemonId::Local).last_chats;
    assert_eq!(remembered.get(&WorkspaceId(1)), None, "and forgets the other");
}

#[test]
fn the_restore_is_owed_until_the_daemon_answers() {
    let path = scratch("owed");
    let daemon = daemon();
    leave_a_split_open(&path, &daemon);
    let before = std::fs::read_to_string(&path).unwrap();

    daemon.set_unreachable(Some("connection refused"));
    let mut app = app_on(&path, &daemon);
    assert_eq!(app.state().screens.workspace.restore, Restore::Owed);
    // The person goes somewhere, and asks for a split, while nothing answers.
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));
    split(&mut app, POLISH, SplitDirection::Right);
    assert!(app.has("workspace-unreachable"), "it says why nothing shows");
    app.assert_accessible();
    app.change(flush_prefs);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        before,
        "what was remembered is untouched while it cannot be checked"
    );

    daemon.set_unreachable(None);
    app.dispatch(ShellMsg::Refresh);
    assert_eq!(app.state().screens.workspace.restore, Restore::Done);
    // Restored [payments, polish] with focus on payments; then daemon-logs
    // opened where the person was looking, and the split they asked for
    // found sidebar-polish already open.
    assert_eq!(panes(&app), (vec![3, 2], 1));
    assert_eq!(route(&app), Some(POLISH));
}

#[test]
fn each_machine_gets_its_own_panes_back() {
    let path = scratch("machines");
    let daemon = daemon();
    let devbox = DaemonId::Saved("devbox".into());
    let mut app = app_on(&path, &daemon);
    app.dispatch(ShellMsg::Navigate(workspace(PAYMENTS)));
    split(&mut app, POLISH, SplitDirection::Right);

    app.dispatch(ShellMsg::SwitchMachine(devbox.clone()));
    assert_eq!(panes(&app), (vec![], 0), "nothing was open on that machine");
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));
    assert_eq!(panes(&app), (vec![3], 0));

    app.dispatch(ShellMsg::SwitchMachine(DaemonId::Local));
    assert_eq!(panes(&app), (vec![1, 2], 1), "this machine's split is back");
    assert_eq!(route(&app), Some(POLISH));
    assert!(app.has("pane-panels-2"));

    app.dispatch(ShellMsg::SwitchMachine(devbox));
    assert_eq!(panes(&app), (vec![3], 0));
}

#[test]
fn a_request_from_before_the_person_moved_on_does_not_take_them_back() {
    let path = scratch("moved-on");
    let daemon = daemon();
    daemon.set_unreachable(Some("connection refused"));
    let mut app = app_on(&path, &daemon);
    split(&mut app, POLISH, SplitDirection::Right);
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));

    daemon.set_unreachable(None);
    app.dispatch(ShellMsg::Refresh);
    assert_eq!(route(&app), Some(LOGS), "where they went last");
    assert_eq!(panes(&app), (vec![3], 0));
}

#[test]
fn the_restored_workspace_gets_its_terminal_dock_loaded() {
    let path = scratch("dock");
    let daemon = daemon();
    leave_a_split_open(&path, &daemon);
    let asked_for_scripts = |daemon: &FakeDaemon| {
        let asked = daemon.requests().into_iter();
        asked
            .filter(|request| matches!(request, ArchcarRequest::GetWorkspaceScriptPrompt { .. }))
            .count()
    };
    let before = asked_for_scripts(&daemon);
    let app = app_on(&path, &daemon);
    assert!(route(&app).is_some());
    assert!(asked_for_scripts(&daemon) > before);
}

#[test]
fn another_daemon_with_a_workspace_of_the_same_name_shows_it() {
    let path = scratch("same-name");
    let daemon = daemon();
    daemon.set_self_id(Some("first"));
    let mut app = app_on(&path, &daemon);
    app.dispatch(ShellMsg::Navigate(workspace(PAYMENTS)));
    assert_eq!(panes(&app), (vec![1], 0));

    // The same connection, answered by a different daemon: what was
    // remembered belongs to the old one and is forgotten.
    daemon.set_self_id(Some("another-daemon"));
    app.dispatch(ShellMsg::Refresh);
    assert_eq!(route(&app), Some(PAYMENTS));
    assert_eq!(panes(&app), (vec![1], 0), "shown, not left loading");
    assert!(app.has("workspace-panes"));
}

#[test]
fn a_replaced_daemon_reusing_the_ids_does_not_reopen_the_old_pane() {
    let path = scratch("reused-ids");
    let daemon = daemon();
    daemon.set_self_id(Some("first"));
    let mut app = app_on(&path, &daemon);
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));
    quit(app);
    // Back on the same daemon, which names itself against what is now
    // remembered.
    let app = app_on(&path, &daemon);
    assert_eq!(route(&app), Some(LOGS));
    quit(app);

    // Another daemon on the same connection, whose workspace 3 is a
    // different workspace in another folder of another repository.
    daemon.set_self_id(Some("another-daemon"));
    daemon.update_inventory(|inventory| {
        let reused = inventory.workspaces.iter_mut().find(|row| row.id == 3).unwrap();
        reused.repository_name = "elsewhere".to_owned();
        reused.path = "/workspaces/elsewhere/daemon-logs".to_owned();
    });
    let mut app = app_on(&path, &daemon);
    assert_eq!(route(&app), None, "not reopened: {:?}", app.state().nav.current());
    assert_eq!(panes(&app).0, Vec::<i64>::new());

    // Going there is the person's own doing, and it opens.
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));
    assert_eq!(route(&app), Some(LOGS));
    assert_eq!(panes(&app), (vec![3], 0));
    assert!(app.has("workspace-panes"));
}

#[test]
fn an_answer_that_does_not_say_which_daemon_it_is_leaves_the_reopened_pane_unchecked() {
    let path = scratch("unidentified");
    let daemon = daemon();
    daemon.set_self_id(Some("first"));
    let mut app = app_on(&path, &daemon);
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));
    quit(app);
    // Back on the same daemon, which names itself against what is now
    // remembered.
    let app = app_on(&path, &daemon);
    assert_eq!(route(&app), Some(LOGS));
    quit(app);

    // On restart the daemon cannot read its own id, so its answer names no
    // daemon. Nothing has been checked against it yet.
    daemon.set_self_id(None);
    let mut app = app_on(&path, &daemon);
    assert_eq!(route(&app), Some(LOGS), "reopened from what was remembered");
    assert_eq!(app.state().screens.workspace.reopened, Some(WorkspaceId(3)));
    assert!(crate::screens::workspace::reopened_unasked(app.state()));

    // The next answer names it, and it is another daemon with the same ids
    // in the same folders: the pane was not where the person left off.
    daemon.set_self_id(Some("another-daemon"));
    app.dispatch(ShellMsg::Refresh);
    assert_eq!(*app.state().nav.current(), Route::default());
    assert_eq!(panes(&app).0, Vec::<i64>::new());
}
