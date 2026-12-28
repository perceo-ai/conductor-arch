//! The Archductor page against a fake daemon.

mod actions;
mod decisions;
mod dialogs;
mod fake;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::archductors::ArchductorTarget;
use archductor_core::session_kind::SessionKind;
use rune::{Key, Mods};

use self::fake::Served;
use super::Registration;
use crate::commands::CommandId;
use crate::screens::Screen;
use crate::domain::ChatId;
use crate::screens::workspace::chat_tabs::{fork::fork, turn_footer::menu_key};
use crate::screens::workspace::composer;
use crate::state::Route;
use crate::strings::archductor as copy;
use crate::strings::chat_cards as card_copy;
use crate::strings::workspaces;
use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, Harness, fixtures};

const FIRST: i64 = fixtures::FIRST_ARCHDUCTOR;
/// The fixtures' second Archductor: paused, watching nothing.
const SECOND: i64 = 2;
/// The workspace composer, drawn for the first Archductor's chat.
const COMPOSER: &str = "composer-1";
const INPUT: &str = "composer-input-1";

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
    assert!(app.has(COMPOSER));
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

/// The requests the composer under the page sent that change the chat.
fn messages(app: &Harness) -> Vec<ArchcarRequest> {
    let requests = app.daemon.requests().into_iter();
    requests
        .filter(|request| {
            matches!(
                request,
                ArchcarRequest::QueueChatInput { .. } | ArchcarRequest::CreateChatThread { .. }
            )
        })
        .collect()
}

#[test]
fn the_workspace_composer_writes_to_its_chat() {
    let (mut app, _) = page(FIRST);
    assert!(app.has(COMPOSER), "{:?}", app.keys());
    app.type_into(INPUT, "How are the release lanes?");
    app.press(Key::Enter, Mods::default());

    let sent = messages(&app);
    let [ArchcarRequest::QueueChatInput { thread_id, input, session_kind, .. }] = sent.as_slice() else {
        panic!("one queued message, not {sent:?}");
    };
    assert_eq!((*thread_id, input.as_str()), (FIRST, "How are the release lanes?"));
    assert_eq!(*session_kind, SessionKind::CLAUDE, "the agent it was made with");
}

#[test]
fn the_composer_shortcuts_work_on_the_page() {
    let (mut app, _) = page(FIRST);
    assert!(Registration::can_run(app.state(), CommandId::FocusComposer));
    assert!(!Registration::can_run(app.state(), CommandId::SendImmediately), "nothing is written");
    app.type_into(INPUT, "Anything stuck?");
    assert!(Registration::can_run(app.state(), CommandId::SendImmediately));
}

#[test]
fn another_agents_model_does_not_open_a_second_chat() {
    let (mut app, _) = page(FIRST);
    app.change(|app| {
        let msg = composer::Msg::SetModel {
            thread_id: FIRST,
            agent: SessionKind::new("codex"),
            model: None,
        };
        composer::update(app, msg);
    });
    assert!(messages(&app).is_empty(), "an Archductor has one chat");
    let said = copy::agent_is_fixed("Release watch", SessionKind::CLAUDE.display_name());
    let state = app.state();
    assert!(state.overlays.toasts.messages().contains(&said.as_str()));
}

#[test]
fn its_chat_keeps_the_model_it_was_told_to_use() {
    let (daemon, _) = daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::ListChatThreads { workspace } if workspace == "archductor-1" => {
            let mut thread = fake::thread(FIRST, "Release watch", "claude");
            thread.model = Some("claude-test-model".to_owned());
            Some(ArchcarResponse::ChatThreads {
                workspace: workspace.clone(),
                threads: vec![thread],
            })
        }
        _ => None,
    });
    let app = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST })
        .start();
    let (home, chat) = super::chat_home(app.state(), FIRST).expect("its chat");
    assert_eq!(home, "archductor-1");
    assert_eq!(chat.model.as_deref(), Some("claude-test-model"));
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
    // Each change is one line of the card (WP-10): where, which chat, what.
    let waiting = card_copy::watch_where("sidebar-polish", "Tighten the row height", "is waiting for input");
    assert!(app.has_text(&waiting), "{:?}", app.texts());
    let unnamed = card_copy::watch_chat(None, 21);
    let finished = card_copy::watch_where("daemon-logs", &unnamed, "finished its turn");
    assert!(app.has_text(&finished), "{:?}", app.texts());
    assert!(!app.has("archductor-intro"));
    assert!(app.snapshot("archductor-watch-update-dark").exists());
    app.assert_accessible();
}

/// The rail on the right is an index of what the person wrote. The updates
/// the background service posts between them are not in it.
#[test]
fn the_message_rail_leaves_out_watch_updates() {
    let (daemon, _) = daemon();
    let chat = FakeChat::new("archductor-1", FIRST);
    let typed = ["Keep the lanes moving.", "What is stuck?", "Nudge it.", "Merge when green."];
    for text in typed {
        chat.user(text);
        chat.agent("On it.");
        for id in [11, 21] {
            chat.user(&format!(
                "[Archductor watch] Your monitored chats changed:\n\
                 - daemon-logs \u{b7} chat (#{id}) finished its turn\n"
            ));
            chat.agent("Noted.");
        }
    }
    chat.serve(&daemon);
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST })
        .start();
    let shown = app.state().screens.workspace.chat.chat(FIRST).expect("its chat");
    let marks: Vec<String> = shown.marks.iter().map(|mark| mark.preview.clone()).collect();
    assert_eq!(marks, typed);
    assert!(app.snapshot("archductor-rail-dark").exists());
}

/// An Archductor is one chat: its turns say how long they took and can be
/// copied, and nothing on the page or behind it forks them.
#[test]
fn an_archductors_chat_cannot_be_forked() {
    let (daemon, _) = daemon();
    FakeChat::conversation("archductor-1", FIRST, 1).serve(&daemon);
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST })
        .start();
    assert!(app.has_text("1m 12s"), "{:?}", app.texts());
    let menu = menu_key(FIRST, "item-5");
    app.click(&format!("{menu}-trigger"));
    assert!(app.has(&format!("{menu}-copy")));
    assert!(!app.has(&format!("{menu}-fork-chat")));
    assert!(!app.has(&format!("{menu}-fork-workspace")));
    assert!(app.snapshot("archductor-turn-menu-dark").exists());
    app.click(&format!("{menu}-copy"));
    assert!(app.take_copied().is_some_and(|copied| copied.starts_with("Answer 1.")));

    // Asked for some other way, it is still not sent.
    app.change(|state| fork(state, ChatId(FIRST), 5, false));
    let requests = app.daemon.requests();
    let forks = requests
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::ForkChatThread { .. }));
    assert_eq!(forks.count(), 0);
}

#[test]
fn an_archductor_that_was_deleted_elsewhere_leaves_the_page() {
    let (mut app, served) = page(FIRST);
    served.remove(FIRST);
    app.emit(ArchcarEvent::ArchductorsChanged {});
    assert_eq!(app.state().nav.current(), &Route::Dashboard);
}
