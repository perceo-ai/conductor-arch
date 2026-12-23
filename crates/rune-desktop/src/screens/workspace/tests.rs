//! The workspace screen, driven through the harness against the fake daemon.

mod chat_pane;
mod drag;
mod parity_panes;
mod restore;
pub(in crate::screens::workspace) mod review;
mod terminal_dock;

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarEvent, ArchcarRequest, ArchcarResponse,
};
use rune::{Key, Mods};

use super::update::layout;
use super::{Msg, update};
use crate::domain::{ChatId, WorkspaceId};
use crate::settings::SplitDirection;
use crate::state::Route;
use crate::strings::workspace as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::Msg as ShellMsg;

/// `payments-retry`, `sidebar-polish` and `daemon-logs` in the fixtures.
const PAYMENTS: &str = fixtures::FIRST_WORKSPACE;
const POLISH: &str = fixtures::SECOND_WORKSPACE;
const LOGS: &str = "daemon-logs";

fn thread(id: i64, title: &str) -> ArchcarChatThread {
    ArchcarChatThread {
        id,
        provider: "claude".to_owned(),
        title: title.to_owned(),
        status: "open".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: "1766400000".to_owned(),
        archived_at: None,
    }
}

/// The fixture inventory, on a daemon that also has chats.
fn daemon() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| {
        // The terminal dock under the pane with focus asks for this.
        if let ArchcarRequest::GetWorkspaceScriptPrompt { workspace, kind } = request {
            return Some(ArchcarResponse::WorkspaceScriptPrompt {
                workspace: workspace.clone(),
                kind: kind.clone(),
                prompt: String::new(),
            });
        }
        let ArchcarRequest::ListChatThreads { workspace } = request else {
            return None;
        };
        let threads = match workspace.as_str() {
            PAYMENTS | "payments-renamed" => {
                vec![thread(11, "Retry with backoff"), thread(12, "Flaky test")]
            }
            POLISH => vec![thread(21, "Row spacing")],
            _ => Vec::new(),
        };
        Some(ArchcarResponse::ChatThreads {
            workspace: workspace.clone(),
            threads,
        })
    });
    daemon
}

fn workspace(name: &str) -> Route {
    Route::Workspace {
        name: name.to_owned(),
    }
}

/// The app showing `name` in one pane.
fn showing(name: &str) -> Harness {
    Harness::builder()
        .daemon(daemon())
        .route(workspace(name))
        .start()
}

fn split(app: &mut Harness, name: &str, direction: SplitDirection) {
    let name = name.to_owned();
    app.change(|state| update(state, Msg::OpenInSplit { name, direction }));
}

/// The workspaces in panes, in order, and which pane has focus.
fn panes(app: &Harness) -> (Vec<i64>, usize) {
    let layout = layout(app.state());
    let ids = layout.workspaces.iter().map(|id| id.0).collect();
    (ids, layout.focused)
}

fn route(app: &Harness) -> Option<&str> {
    app.state().nav.workspace()
}

#[test]
fn one_pane_names_its_workspace_and_branch() {
    let mut app = showing(PAYMENTS);
    assert_eq!(panes(&app), (vec![1], 0));

    let tree = app.dump_tree("workspace-one-pane");
    let pane = tree.find("pane-1").expect("the pane");
    assert_eq!(pane.role, "region");
    assert_eq!(pane.name.as_deref(), Some("Payments Retry workspace"));
    assert!(pane.names().contains(&"Branch work/payments-retry"));
    assert!(app.has_text("Payments Retry"));
    assert!(app.has_text("Retry with backoff"), "its first chat");
    assert!(app.has("pane-panels-1"), "a lone pane has the full workbench");
    assert!(!app.has("pane-close-1"), "nothing to close back to");
    app.assert_accessible();

    assert!(app.snapshot("workspace-one-pane-dark").exists());
    let mut light = Harness::builder()
        .light()
        .daemon(daemon())
        .route(workspace(PAYMENTS))
        .start();
    assert!(light.snapshot("workspace-one-pane-light").exists());
}

#[test]
fn a_second_workspace_opens_in_a_split_and_takes_focus_and_the_workbench() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);

    assert_eq!(panes(&app), (vec![1, 2], 1));
    assert_eq!(route(&app), Some(POLISH), "the route follows the focus");
    assert!(app.has("pane-panels-2"), "the focused pane has the workbench");
    assert!(!app.has("pane-panels-1"), "the other shows its chat only");
    assert!(app.has_text("Retry with backoff") && app.has_text("Row spacing"));

    let tree = app.dump_tree("workspace-split-right");
    let names: Vec<_> = ["pane-1", "pane-2"]
        .map(|key| tree.find(key).unwrap().name.clone().unwrap())
        .into();
    assert_eq!(
        names,
        [
            "Payments Retry workspace",
            "Sidebar Polish workspace, focused pane"
        ]
    );
    for key in ["pane-close-1", "pane-close-2"] {
        assert_eq!(tree.find(key).unwrap().role, "button");
    }
    app.assert_accessible();
    assert!(app.snapshot("workspace-split-right-dark").exists());

    // Pressing the other pane moves the focus, and the workbench with it.
    let [x, y, width, height] = app.rect("pane-title-1").expect("the other pane's title");
    app.click_at(x + width / 2.0, y + height / 2.0);
    assert_eq!(panes(&app), (vec![1, 2], 0));
    assert_eq!(route(&app), Some(PAYMENTS));
    assert!(app.has("pane-panels-1") && !app.has("pane-panels-2"));
}

#[test]
fn split_panes_render_in_both_themes_and_both_directions() {
    for (direction, name) in [
        (SplitDirection::Right, "workspace-split-right"),
        (SplitDirection::Down, "workspace-split-down"),
    ] {
        for dark in [true, false] {
            let builder = Harness::builder().daemon(daemon());
            let builder = if dark { builder } else { builder.light() };
            let mut app = builder.route(workspace(PAYMENTS)).start();
            split(&mut app, POLISH, direction);
            let theme = if dark { "dark" } else { "light" };
            assert!(app.snapshot(&format!("{name}-{theme}")).exists());
            app.assert_accessible();
        }
    }
}

#[test]
fn moving_focus_and_closing_add_nothing_to_the_history() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    app.change(|state| update(state, Msg::FocusPane(0)));
    assert_eq!(route(&app), Some(PAYMENTS));

    // History is dashboard, then the workspace page. Focus moving between
    // the panes re-pointed that stop; it did not add one.
    app.dispatch(ShellMsg::Back);
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
    assert!(!app.state().nav.can_go_back());
}

#[test]
fn closing_a_pane_leaves_the_other_and_closing_the_last_leaves_the_page() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);

    app.click("pane-close-2");
    assert_eq!(panes(&app), (vec![1], 0));
    assert_eq!(route(&app), Some(PAYMENTS));
    assert!(!app.has("pane-2") && !app.has("pane-close-1"));
    assert!(app.has("pane-panels-1"), "the workbench follows");

    app.change(|state| update(state, Msg::ClosePane(0)));
    assert_eq!(panes(&app), (vec![], 0));
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
}

#[test]
fn back_and_forward_walk_the_workspaces_that_were_opened() {
    let mut app = showing(PAYMENTS);
    app.dispatch(ShellMsg::Navigate(workspace(POLISH)));
    assert_eq!(panes(&app), (vec![2], 0), "one pane: it shows the new one");
    app.dispatch(ShellMsg::Navigate(Route::Settings));

    app.click("nav-back");
    assert_eq!(route(&app), Some(POLISH));
    app.click("nav-back");
    assert_eq!(route(&app), Some(PAYMENTS));
    assert_eq!(panes(&app), (vec![1], 0), "the pane shows where Back went");
    app.click("nav-forward");
    assert_eq!(panes(&app), (vec![2], 0));
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    app.press(Key::Command('['), command);
    assert_eq!(route(&app), Some(PAYMENTS), "the shortcut walks it too");
}

#[test]
fn back_to_a_workspace_in_the_other_pane_focuses_that_pane() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    app.dispatch(ShellMsg::Navigate(workspace(LOGS)));
    assert_eq!(panes(&app), (vec![1, 3], 1), "it took the focused pane");

    app.dispatch(ShellMsg::Back);
    assert_eq!(route(&app), Some(POLISH));
    assert_eq!(panes(&app), (vec![1, 2], 1));
    app.dispatch(ShellMsg::Back);
    assert_eq!(panes(&app), (vec![1, 2], 0), "already open: focus moved");
}

#[test]
fn leaving_the_workspace_page_keeps_the_panes() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Down);
    app.click("page-dashboard");
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
    assert_eq!(panes(&app), (vec![1, 2], 1), "nothing closed");

    app.click("workspace-payments-retry");
    assert_eq!(panes(&app), (vec![1, 2], 0), "the split is as it was left");
    assert_eq!(layout(app.state()).direction, SplitDirection::Down);
}

#[test]
fn the_grip_menu_does_what_dragging_does_from_the_keyboard() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);

    let tree = app.tree();
    let grip = tree
        .find_role("button", "Move or close the Sidebar Polish pane")
        .expect("the grip is a named button");
    assert!(grip.can("click"));

    app.click("pane-arrange-2-trigger");
    assert!(app.has_text(copy::MOVE_TO_OTHER_SIDE));
    app.assert_accessible();
    app.press(Key::Down, Mods::default());
    app.press(Key::Enter, Mods::default());
    assert_eq!(panes(&app), (vec![2, 1], 0), "traded places; focus went along");
    assert_eq!(route(&app), Some(POLISH));
    assert!(!app.has_text(copy::MOVE_TO_OTHER_SIDE), "the menu closed");

    app.click("pane-arrange-2-trigger");
    app.click("pane-restack-2");
    assert_eq!(layout(app.state()).direction, SplitDirection::Down);
    app.click("pane-arrange-2-trigger");
    assert!(app.has_text(copy::PANES_SIDE_BY_SIDE), "and it offers the way back");
    app.click("pane-close-item-2");
    assert_eq!(panes(&app), (vec![1], 0));
}

#[test]
fn a_pull_request_can_be_opened_from_the_bar() {
    let mut app = showing(LOGS);
    app.click("pane-open-3-trigger");
    assert!(app.has_text(copy::OPEN_PULL_REQUEST));
    app.assert_accessible();
    app.click("pane-open-3-pull-request");
    assert_eq!(app.state().screens.workspace.menu, None);
    assert_eq!(app.state().shell.notice, None);
    assert_eq!(app.runtime().take_url_requests().len(), 1);

    // A workspace with no pull request still has its folder to open.
    let mut app = showing(PAYMENTS);
    app.click("pane-open-1-trigger");
    assert!(!app.has("pane-open-1-pull-request"));
    assert!(app.has("pane-open-1-folder-0"));
}

#[test]
fn a_rename_moves_the_pane_its_chat_and_the_selection_together() {
    let mut app = showing(PAYMENTS);
    let (workspace, chat) = (WorkspaceId(1), ChatId(12));
    app.change(|state| update(state, Msg::SelectChat { workspace, chat }));
    assert!(app.has_text("Flaky test"));

    app.daemon.update_inventory(|inventory| {
        inventory.workspaces[0].name = "payments-renamed".to_owned();
    });
    app.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: PAYMENTS.to_owned(),
        new_name: "payments-renamed".to_owned(),
    });

    assert_eq!(panes(&app), (vec![1], 0), "the same pane");
    assert_eq!(route(&app), Some("payments-renamed"));
    assert!(app.has_text("Payments Renamed"));
    assert!(app.has_text("Flaky test"), "still on the chat it was on");
}

#[test]
fn archiving_a_workspace_closes_its_pane() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    app.daemon.update_inventory(|inventory| {
        inventory.workspaces[1].status = "archived".to_owned();
    });
    app.dispatch(ShellMsg::Refresh);
    assert_eq!(panes(&app), (vec![1], 0));
    assert_eq!(route(&app), Some(PAYMENTS), "the other pane takes over");

    // Deleted, not archived: gone from the list altogether.
    app.daemon.update_inventory(|inventory| {
        inventory.workspaces.remove(0);
    });
    app.dispatch(ShellMsg::Refresh);
    assert_eq!(panes(&app), (vec![], 0));
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
}

#[test]
fn an_archived_workspace_says_so_instead_of_opening() {
    let app = showing("shelved-idea");
    assert!(app.has("workspace-archived"));
    assert!(app.has_text("Shelved Idea is archived"));
    assert_eq!(panes(&app), (vec![], 0));
    app.assert_accessible();
}

#[test]
fn coming_back_to_the_window_reads_everything_again() {
    let mut app = showing(PAYMENTS);
    let chats_asked = |app: &Harness| {
        let asked = app.daemon.requests().into_iter();
        asked
            .filter(|request| matches!(request, ArchcarRequest::ListChatThreads { .. }))
            .count()
    };
    let before = (app.daemon.requests().len(), chats_asked(&app));
    app.set_window_focused(false);
    assert_eq!(app.daemon.requests().len(), before.0, "leaving reads nothing");
    app.set_window_focused(true);
    assert!(app.daemon.requests().len() > before.0, "the inventory");
    assert!(chats_asked(&app) > before.1, "and the open pane's chats");
}
