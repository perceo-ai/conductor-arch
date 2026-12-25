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
    // One list holds every agent's models; the model picked is Codex's, so
    // the agent goes with it.
    let model = crate::domain::models::models("codex")
        .last()
        .map(|model| model.id.clone())
        .expect("codex offers models");
    app.click("archductor-agent-trigger");
    assert!(app.has(&format!(
        "archductor-agent-option-{}",
        crate::ui::agent_model_choice_id("codex", Some(&model))
    )));
    app.press(rune::Key::Escape, rune::Mods::default());
    let picked = model.clone();
    app.change(move |app| {
        let pick = crate::screens::archductor::Msg::Pick {
            agent: "codex".to_owned(),
            model: Some(picked),
        };
        crate::screens::archductor::update(app, pick);
    });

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
            model: Some(model),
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

/// The agent is not picked first and the model second: one select lists
/// every model under its agent, and untouched it sends the agent's default.
#[test]
fn an_untouched_form_sends_the_agents_default_model() {
    let (mut app, _served) = creating();
    assert!(app.has("archductor-agent-trigger"), "{:?}", app.keys());
    assert!(!app.has("archductor-agent-0"), "the agent switch is gone");
    app.type_into("archductor-name", "Night shift");
    app.click("archductor-create-submit");
    let default = crate::domain::models::default_model("claude").map(|model| model.id.clone());
    assert!(default.is_some());
    assert_eq!(
        changes(&app),
        [ArchcarRequest::CreateArchductor {
            name: "Night shift".to_owned(),
            provider: Some("claude".to_owned()),
            model: default,
            targets: Vec::new(),
            message: None,
        }]
    );
}
