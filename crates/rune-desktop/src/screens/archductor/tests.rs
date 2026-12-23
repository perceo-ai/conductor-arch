//! The Archductor page against a fake daemon.

mod dialogs;
mod fake;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::archductors::ArchductorTarget;
use rune::{Key, Mods};

use self::fake::Served;
use crate::state::Route;
use crate::strings::archductor as copy;
use crate::strings::workspaces;
use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, Harness, fixtures};

const FIRST: i64 = fixtures::FIRST_ARCHDUCTOR;
/// The fixtures' second Archductor: paused, watching nothing.
const SECOND: i64 = 2;

fn daemon() -> (FakeDaemon, Served) {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let served = Served::on(&daemon);
    (daemon, served)
}

fn page(id: i64) -> (Harness, Served) {
    let (daemon, served) = daemon();
    let harness = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id })
        .start();
    (harness, served)
}

/// The requests that change an Archductor, oldest first.
fn changes(app: &Harness) -> Vec<ArchcarRequest> {
    app.daemon
        .requests()
        .into_iter()
        .filter(|request| {
            matches!(
                request,
                ArchcarRequest::CreateArchductor { .. }
                    | ArchcarRequest::RenameArchductor { .. }
                    | ArchcarRequest::DeleteArchductor { .. }
                    | ArchcarRequest::SetArchductorTargets { .. }
                    | ArchcarRequest::SetArchductorWatchPaused { .. }
            )
        })
        .collect()
}

#[test]
fn shows_who_it_is_and_what_it_watches() {
    let (mut app, _) = page(FIRST);
    assert!(app.snapshot("archductor-dark").exists());
    let tree = app.dump_tree("archductor");

    assert!(app.has_text("Release watch"));
    assert!(app.has_text(&copy::kind("Claude Code")), "{:?}", app.texts());
    let strip = tree.find("archductor-watching").expect("the strip");
    assert_eq!(strip.role, "list");
    assert_eq!(strip.name.as_deref(), Some(copy::WATCHING));
    // A chip says where its workspace stands in words, not by colour alone.
    let waiting = tree.find("watching-workspace-sidebar-polish").expect("a chip");
    assert_eq!(waiting.role, "list-item");
    assert_eq!(
        waiting.name.as_deref(),
        Some(copy::workspace_chip("sidebar-polish", Some(workspaces::NEEDS_YOU)).as_str())
    );
    assert!(app.has_text(workspaces::REVIEW), "daemon-logs has an open pull request");
    assert!(app.has("archductor-intro"), "an empty chat says what this is");
    assert!(app.has("archductor-message"));
    app.assert_accessible();
}

#[test]
fn renders_light() {
    let (daemon, _) = daemon();
    let mut app = Harness::builder()
        .light()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST })
        .start();
    assert!(app.snapshot("archductor-light").exists());
    app.assert_accessible();
}

#[test]
fn a_paused_archductor_watching_nothing_says_both() {
    let (mut app, _) = page(SECOND);
    assert!(app.has("watching-nothing"));
    assert!(app.has("watching-paused"));
    assert!(app.has_text(copy::RESUME));
    assert!(app.snapshot("archductor-nothing-dark").exists());
    app.assert_accessible();
}

#[test]
fn a_chat_it_watches_is_named_with_its_workspace() {
    let (daemon, served) = daemon();
    served.edit(FIRST, |archductor| {
        archductor.targets.push(ArchductorTarget::Chat {
            workspace: "daemon-logs".to_owned(),
            thread_id: 21,
            title: Some("Rotate the logs".to_owned()),
        });
    });
    let app = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST })
        .start();
    let tree = app.tree();
    let chip = tree.find("watching-chat-21").expect("the chat's chip");
    // This window has not opened that chat, so it does not guess its state.
    assert_eq!(
        chip.name.as_deref(),
        Some(copy::chat_chip("Rotate the logs", "daemon-logs", None).as_str())
    );
    app.assert_accessible();
}

#[test]
fn pauses_and_resumes_watching() {
    let (mut app, served) = page(FIRST);
    app.click("archductor-pause");
    assert_eq!(
        changes(&app),
        [ArchcarRequest::SetArchductorWatchPaused {
            id: FIRST,
            paused: true
        }]
    );
    assert!(served.get(FIRST).watch_paused);
    assert!(app.has("watching-paused"), "{:?}", app.keys());
    assert!(app.has_text(copy::RESUME));
    assert!(app.snapshot("archductor-paused-dark").exists());

    app.click("archductor-pause");
    assert!(!served.get(FIRST).watch_paused);
    assert!(!app.has("watching-paused"));
    assert!(app.has_text(copy::PAUSE));
}

#[test]
fn deleting_asks_first() {
    let (mut app, served) = page(FIRST);
    app.click("archductor-more-trigger");
    app.click("archductor-more-delete");
    assert!(app.has("prompt-confirm"));
    assert!(changes(&app).is_empty(), "nothing is sent before the answer");

    app.click("prompt-cancel");
    assert!(changes(&app).is_empty(), "and nothing after a no");

    app.click("archductor-more-trigger");
    app.click("archductor-more-delete");
    app.click("prompt-confirm");
    assert_eq!(changes(&app), [ArchcarRequest::DeleteArchductor { id: FIRST }]);
    assert!(served.list().iter().all(|archductor| archductor.id != FIRST));
    assert_eq!(app.state().nav.current(), &Route::Dashboard, "its page is gone");
}

#[test]
fn renames_from_the_page() {
    let (mut app, served) = page(FIRST);
    app.click("archductor-more-trigger");
    app.click("archductor-more-rename");
    // The current name starts selected, so typing replaces it.
    app.press(Key::Text("Release captain".into()), Mods::default());
    app.click("prompt-confirm");
    assert_eq!(served.get(FIRST).name, "Release captain");
    assert!(app.has_text("Release captain"));
}

#[test]
fn sends_a_message_to_its_chat_in_its_own_workspace() {
    let (mut app, _) = page(FIRST);
    app.daemon.respond(|request| match request {
        ArchcarRequest::EnsureChatThreadSession { .. } | ArchcarRequest::QueueChatInput { .. } => {
            Some(ArchcarResponse::Ack)
        }
        _ => None,
    });
    app.type_into("archductor-message", "  How are the release lanes?  ");
    app.click("archductor-send");

    let requests = app.daemon.requests();
    assert!(
        requests.iter().any(|request| matches!(
            request,
            ArchcarRequest::EnsureChatThreadSession { workspace, thread_id: 1, .. }
                if workspace == "archductor-1"
        )),
        "the agent is started in the Archductor's hidden workspace"
    );
    assert!(requests.iter().any(|request| matches!(
        request,
        ArchcarRequest::QueueChatInput { thread_id: 1, input, .. }
            if input == "How are the release lanes?"
    )));
}

#[test]
fn a_message_that_could_not_be_sent_stays_in_the_box() {
    // The plain fake has no answer for starting a session.
    let (mut app, _) = page(FIRST);
    app.type_into("archductor-message", "Anything stuck?");
    app.click("archductor-send");
    let state = app.state();
    let draft = &state.screens.archductor.drafts[&FIRST];
    assert_eq!(draft.text.text, "Anything stuck?");
    assert!(!draft.sending);
    assert!(state.overlays.toasts.messages().contains(&copy::SEND_FAILED));
}

#[test]
fn watch_updates_are_cards_in_its_chat() {
    let (daemon, _) = daemon();
    let chat = FakeChat::new("archductor-1", FIRST);
    chat.user("Keep the release lanes moving.");
    chat.agent("Watching two workspaces.");
    chat.user(
        "[Archductor watch] Your monitored chats changed:\n\
         - sidebar-polish \u{b7} chat \"Tighten the row height\" (#11) is waiting for input\n\
         - daemon-logs \u{b7} chat (#21) finished its turn\n",
    );
    chat.serve(&daemon);
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST })
        .start();
    assert!(app.has_text(&copy::watch_changes(2)), "{:?}", app.texts());
    assert!(app.has_text("is waiting for input"));
    assert!(app.has_text(&copy::chat_number(21)));
    assert!(!app.has("archductor-intro"));
    assert!(app.snapshot("archductor-watch-update-dark").exists());
    app.assert_accessible();
}

#[test]
fn an_archductor_that_was_deleted_elsewhere_leaves_the_page() {
    let (mut app, served) = page(FIRST);
    served.remove(FIRST);
    app.emit(ArchcarEvent::ArchductorsChanged {});
    assert_eq!(app.state().nav.current(), &Route::Dashboard);
}
