//! New Archductor, and changing what one watches.

use archductor_core::archcar::protocol::ArchcarRequest;
use archductor_core::archductors::{ArchductorTarget, ArchductorTargetSpec};

use super::{FIRST, changes, daemon, page};
use crate::daemon::DaemonError;
use crate::state::Route;
use crate::strings::archductor as copy;
use crate::testing::Harness;

fn workspace(name: &str) -> ArchductorTargetSpec {
    ArchductorTargetSpec::Workspace {
        workspace: name.to_owned(),
    }
}

/// The app on the dashboard, with the new-Archductor dialog open from the
/// sidebar.
fn creating() -> (Harness, super::Served) {
    let (daemon, served) = daemon();
    let mut app = Harness::builder().daemon(daemon).start();
    app.click("new-archductor");
    (app, served)
}

#[test]
fn creates_one_watching_a_workspace_and_a_chat() {
    let (mut app, served) = creating();
    assert!(app.has("archductor-name"), "{:?}", app.keys());
    app.type_into("archductor-name", "  Release captain ");
    app.type_into("archductor-instructions", "Keep the lanes moving.");
    app.click("archductor-agent-1");

    app.click("archductor-create-choose");
    app.click("archductor-pick-workspace-daemon-logs");
    app.click("archductor-pick-chat-11");
    // One chat of two is picked, so its workspace is partly checked.
    assert!(app.snapshot("archductor-picker-dark").exists());
    assert!(app.has_text(&copy::picked(1, 1)));
    app.click("archductor-pick-use");

    assert!(app.has("watching-workspace-daemon-logs"), "{:?}", app.keys());
    assert!(app.has("watching-chat-11"));
    assert!(app.snapshot("archductor-create-dark").exists());
    app.assert_accessible();

    app.click("archductor-create-submit");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::CreateArchductor {
            name: "Release captain".to_owned(),
            provider: Some("codex".to_owned()),
            targets: vec![
                workspace("daemon-logs"),
                ArchductorTargetSpec::Chat { thread_id: 11 }
            ],
            message: Some("Keep the lanes moving.".to_owned()),
        }]
    );
    // What the daemon holds is what the CLI lists: the same two.
    let made = served.get(3);
    assert_eq!(
        made.targets,
        [
            ArchductorTarget::Workspace {
                workspace: "daemon-logs".to_owned()
            },
            ArchductorTarget::Chat {
                workspace: "sidebar-polish".to_owned(),
                thread_id: 11,
                title: Some("Tighten the row height".to_owned()),
            },
        ]
    );
    assert_eq!(app.state().nav.current(), &Route::Archductor { id: 3 });
    assert!(!app.has("archductor-name"), "the dialog closed");
    assert!(app.has("watching-chat-11"), "and its page shows what it watches");
}

#[test]
fn going_back_from_the_picker_keeps_what_was_picked_before() {
    let (mut app, _) = creating();
    app.click("archductor-create-choose");
    app.click("archductor-pick-workspace-daemon-logs");
    app.click("archductor-pick-back");
    assert!(app.has("archductor-name"));
    assert!(!app.has("watching-workspace-daemon-logs"));
}

#[test]
fn a_new_archductor_needs_a_name() {
    let (mut app, _) = creating();
    app.click("archductor-create-submit");
    assert!(app.has_text(copy::NAME_NEEDED));
    assert_eq!(changes(&app), []);
}

#[test]
fn a_refused_create_keeps_the_form_and_says_why() {
    let (mut app, _) = creating();
    app.daemon.respond(|request| match request {
        ArchcarRequest::CreateArchductor { .. } => Some(
            archductor_core::archcar::protocol::ArchcarResponse::Error {
                message: "that name is taken".to_owned(),
            },
        ),
        _ => None,
    });
    app.type_into("archductor-name", "Release watch");
    app.click("archductor-create-submit");
    let reason = DaemonError::Refused("that name is taken".to_owned()).to_string();
    assert!(app.has("archductor-create-failure"));
    assert!(app.has_text(&reason), "{:?}", app.texts());
    assert!(app.has("archductor-name"), "what was typed stays");
}

#[test]
fn the_picker_is_checkboxes_grouped_by_repository() {
    let (mut app, _) = page(FIRST);
    app.click("archductor-choose");
    assert!(app.has_text(&copy::watch_title("Release watch")));
    let tree = app.dump_tree("archductor-watch");

    let list = tree.find("archductor-pick-list").expect("the list");
    assert_eq!(list.role, "group");
    assert_eq!(list.name.as_deref(), Some(copy::PICKER));
    let heading = tree
        .find("archductor-pick-repository-conductor")
        .expect("a repository heading");
    assert_eq!(heading.role, "heading");
    assert_eq!(heading.name.as_deref(), Some("conductor"));
    assert!(tree.find_role("group", "storefront").is_some());

    // Release watch already watches all of sidebar-polish.
    let watched = tree
        .find("archductor-pick-workspace-sidebar-polish")
        .expect("a workspace row");
    assert_eq!(watched.role, "check-box");
    assert!(watched.has_state("checked"), "{:?}", watched.states);
    // So its chats are covered: checked, disabled, and saying why.
    let covered = tree.find("archductor-pick-chat-11").expect("a chat row");
    assert_eq!(covered.role, "check-box");
    assert!(!covered.can("click"), "a covered chat cannot be pressed");
    assert!(covered.has_state("disabled"), "{:?}", covered.states);
    assert_eq!(covered.description.as_deref(), Some(copy::IMPLIED));
    assert_eq!(
        tree.find("archductor-pick-chat-12").and_then(|chat| chat.name.clone()),
        Some(copy::chat_number(12)),
        "an untitled chat goes by its number"
    );
    assert!(tree.find("archductor-pick-chat-13").is_none(), "terminals are not chats");
    assert!(
        tree.find("archductor-pick-workspace-shelved-idea").is_none(),
        "archived workspaces cannot be watched"
    );
    assert!(app.snapshot("archductor-watch-dark").exists());
    app.assert_accessible();
}

#[test]
fn a_covered_chat_ignores_a_press() {
    let (mut app, _) = page(FIRST);
    app.click("archductor-choose");
    app.click("archductor-pick-chat-11");
    assert!(app.has_text(&copy::picked(2, 0)));
}

#[test]
fn changes_what_it_watches() {
    let (mut app, served) = page(FIRST);
    app.click("archductor-choose");
    // Narrow from the whole workspace to one of its chats.
    app.click("archductor-pick-workspace-sidebar-polish");
    app.click("archductor-pick-chat-12");
    assert!(app.has_text(&copy::picked(1, 1)));
    app.click("archductor-watch-submit");

    assert_eq!(
        changes(&app),
        [ArchcarRequest::SetArchductorTargets {
            id: FIRST,
            targets: vec![
                workspace("daemon-logs"),
                ArchductorTargetSpec::Chat { thread_id: 12 }
            ],
        }]
    );
    assert_eq!(served.get(FIRST).targets.len(), 2);
    assert!(!app.has("archductor-pick-list"), "the dialog closed");
    assert!(app.has("watching-chat-12"), "{:?}", app.keys());
    assert!(!app.has("watching-workspace-sidebar-polish"));
}

#[test]
fn watching_nothing_can_be_saved() {
    let (mut app, served) = page(FIRST);
    app.click("archductor-add");
    app.click("archductor-pick-workspace-sidebar-polish");
    app.click("archductor-pick-workspace-daemon-logs");
    assert!(app.has_text(copy::NOTHING_PICKED));
    app.click("archductor-watch-submit");
    assert_eq!(served.get(FIRST).targets, []);
    assert!(app.has("watching-nothing"));
}

#[test]
fn the_filter_keeps_a_matching_chat_and_its_workspace() {
    let (mut app, _) = page(FIRST);
    app.click("archductor-choose");
    app.type_into("archductor-pick-filter", "rotate");
    assert!(app.has("archductor-pick-chat-21"));
    assert!(app.has("archductor-pick-workspace-daemon-logs"));
    assert!(!app.has("archductor-pick-workspace-sidebar-polish"));

    app.type_into("archductor-pick-filter", " nothing like this");
    assert!(app.has_text(copy::NO_MATCH));
}

#[test]
fn the_sidebar_menu_opens_the_same_dialog() {
    let (daemon, _) = daemon();
    let mut app = Harness::builder().daemon(daemon).start();
    app.secondary_click("archductor-1");
    app.click("context-menu-targets");
    assert!(app.has_text(&copy::watch_title("Release watch")));
    assert!(app.has("archductor-pick-list"));
}

/// Every agent's name reads whole however many agents the machine has: a
/// segment is as wide as the longest name needs, not a share of a fixed
/// width that shrinks with each agent added.
#[test]
fn agent_names_are_not_squeezed_as_agents_are_added() {
    use crate::screens::dialogs::Agent;
    use crate::screens::dialogs::picker::Fetch;

    let (mut app, _served) = creating();
    let segment = |app: &Harness, index: usize| {
        app.rect(&format!("archductor-agent-{index}"))
            .unwrap_or_else(|| panic!("no agent segment {index}"))
    };
    // Two agents: "Claude Code" has the room it needs.
    let [_, _, roomy, _] = segment(&app, 0);
    app.change(|app| {
        let agent = |key: &str, name: &str| Agent {
            key: key.to_owned(),
            name: name.to_owned(),
            managed: true,
            reduced: false,
        };
        app.screens.dialogs.agents.fetch = Fetch::Ready(vec![
            agent("claude", "Claude Code"),
            agent("codex", "Codex"),
            agent("gemini", "Gemini"),
            agent("opencode", "OpenCode"),
            agent("cursor", "Cursor"),
        ]);
    });
    let [first_x, line, width, _] = segment(&app, 0);
    assert!((width - roomy).abs() < 0.5, "five agents: {width}, two: {roomy}");
    let [last_x, last_line, last_width, _] = segment(&app, 4);
    assert!((last_line - line).abs() < 0.5, "the segments stay on one line");
    assert!((last_width - width).abs() < 0.5, "{last_width} {width}");
    // The whole control still fits the dialog's field column.
    let [name_x, _, name_width, _] = app.rect("archductor-name").expect("the name field");
    assert!(first_x >= name_x - 0.5);
    assert!(last_x + last_width <= name_x + name_width + 0.5);
    assert!(app.snapshot("archductor-create-five-agents-dark").exists());
    app.assert_accessible();
}
