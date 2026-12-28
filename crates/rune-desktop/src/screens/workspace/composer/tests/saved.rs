//! Unsent messages: kept over a restart, and marked where they wait.

use std::path::PathBuf;

use rune::{Key, Mods};

use super::desk::{Desk, OTHER_THREAD, THREAD};
use super::{draft, input, type_text};
use crate::domain::updates::{Delivery, Ready, Status, Version};
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::composer::document::{Chip, Node};
use crate::screens::workspace::composer::{Msg, is_writing, keys, limits, model, quote, update};
use crate::settings::PrefsStore;
use crate::state::Route;
use crate::strings::chat_tabs::UNSENT;
use crate::strings::updates;
use crate::testing::scratch::Scratch;
use crate::testing::{Harness, fixtures};
use crate::update::{Msg as ShellMsg, flush_prefs};

/// The app on `desk`, remembering things in the file at `path`.
fn start(desk: &Desk, path: &std::path::Path) -> Harness {
    let store = PrefsStore::file_without_timer(path.to_path_buf());
    desk.open_in(Harness::builder().prefs(store))
}

fn file(scratch: &Scratch) -> PathBuf {
    scratch.root().join("prefs.json")
}

fn description(harness: &Harness, key: &str) -> String {
    let tree = harness.tree();
    let node = tree.find(key).unwrap_or_else(|| panic!("{key}: {:?}", harness.keys()));
    let said = [&node.name, &node.description];
    said.into_iter().flatten().cloned().collect::<Vec<_>>().join(" | ")
}

#[test]
fn an_unsent_message_is_there_after_a_restart() {
    let scratch = Scratch::new("drafts");
    let path = file(&scratch);
    let desk = Desk::default();
    let mut harness = start(&desk, &path);
    type_text(&mut harness, "See @retq");
    harness.press(Key::Enter, Mods::NONE);
    type_text(&mut harness, "and\nfix it");
    let typed = draft(&harness);
    assert_eq!(typed, "See @crates/payments/src/retry_queue.rs and\nfix it");
    harness.change(flush_prefs);
    drop(harness);

    let mut harness = start(&desk, &path);
    assert_eq!(draft(&harness), typed, "the file is still a file");
    harness.focus(&input());
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(desk.queued(), [typed]);
    harness.change(flush_prefs);
    drop(harness);

    assert_eq!(draft(&start(&desk, &path)), "", "a sent message does not come back");
}

/// They come back as the chips they were, not as the text they are sent as.
#[test]
fn an_unsent_quote_and_pull_request_are_there_after_a_restart() {
    let scratch = Scratch::new("drafts-chips");
    let path = file(&scratch);
    let desk = Desk::default();
    let runs = |harness: &Harness| {
        let app = harness.state();
        let key = model::draft_key(app, THREAD);
        app.screens.workspace.composer.draft(&key).document()
    };
    let mut harness = start(&desk, &path);
    harness.change_with(|app, tx| quote::add(app, THREAD, "It waits\nfor ever", tx));
    type_text(&mut harness, "as in #311");
    harness.press(Key::Enter, Mods::NONE);
    let written = runs(&harness);
    let is_chip = |chip: &Chip| written.0.contains(&Node::Chip(chip.clone()));
    assert!(is_chip(&Chip::Quote { text: "It waits\nfor ever".to_owned() }), "{written:?}");
    let url = "https://example.invalid/pull/311".to_owned();
    assert!(is_chip(&Chip::PullRequest { number: 311, url }), "{written:?}");
    harness.change(flush_prefs);
    drop(harness);

    assert_eq!(runs(&start(&desk, &path)), written);
}

#[test]
fn what_is_typed_is_saved_a_moment_later_without_quitting() {
    let scratch = Scratch::new("drafts-soon");
    let path = file(&scratch);
    let desk = Desk::default();
    let mut harness = start(&desk, &path);
    type_text(&mut harness, "Half a thought");
    harness.advance(f64::from(limits::DRAFT_SAVED_AFTER) + 0.1);
    harness.state().prefs_store.fire_timer();
    // Not closed: as if the app had crashed.
    assert_eq!(draft(&start(&desk, &path)), "Half a thought");
}

#[test]
fn a_chat_with_an_unsent_message_has_a_pencil() {
    let desk = Desk::default();
    let mut harness = desk.open();
    let tab = |chat: i64| format!("chat-tab-{chat}");
    let row = format!("workspace-{}", fixtures::FIRST_WORKSPACE);
    type_text(&mut harness, "Half a thought");
    let unsent = UNSENT.to_lowercase();
    assert!(!description(&harness, &tab(THREAD)).contains(&unsent), "it is right there");

    harness.click(&tab(OTHER_THREAD));
    assert!(description(&harness, &tab(THREAD)).contains(&unsent));
    assert!(harness.has(&format!("chat-tab-unsent-{THREAD}")));
    assert!(!harness.has(&format!("chat-tab-unsent-{OTHER_THREAD}")));
    assert!(!description(&harness, &row).contains(UNSENT), "the tab says it");
    assert!(harness.snapshot("composer-unsent-tab-dark").exists());

    let name = fixtures::SECOND_WORKSPACE.to_owned();
    harness.dispatch(ShellMsg::Navigate(Route::Workspace { name }));
    assert!(description(&harness, &row).contains(UNSENT), "{}", description(&harness, &row));
    assert!(harness.snapshot("composer-unsent-row-dark").exists());
    harness.assert_accessible();
}

#[test]
fn a_new_workspace_with_an_old_id_does_not_get_the_message() {
    let desk = Desk::default();
    let mut harness = desk.open();
    type_text(&mut harness, "For the old one");
    harness.change(flush_prefs);
    harness.change(|app| {
        use crate::settings::Sighting;
        let daemon = app.daemon.identity();
        let id = app.inventory.workspace(fixtures::FIRST_WORKSPACE).unwrap().id;
        let elsewhere = [(id, "/somewhere/else".to_owned())].into();
        assert!(app.prefs.daemons.reconcile(&daemon, &Sighting::now(None, elsewhere)));
        super::super::drop_forgotten(app);
        flush_prefs(app);
        let view = app.prefs.view(&daemon);
        assert!(view.draft(Some(WorkspaceId(id.0)), ChatId(THREAD)).is_none());
    });
}

#[test]
fn an_update_is_not_offered_while_a_message_is_being_written() {
    let desk = Desk::default();
    let mut harness = desk.open_idle();
    type_text(&mut harness, "Half a thought");
    let version = Version::parse("9.9.9").unwrap();
    let ready = Ready { version, delivery: Delivery::Restart };
    harness.state().os.updater.script(Status::Ready(ready));
    harness.advance(0.1);
    let offered = |harness: &Harness| harness.has_text(updates::RESTART);
    assert!(is_writing(harness.state()));
    assert!(!offered(&harness));
    // Left alone for long enough, it no longer holds the update up.
    harness.advance(f64::from(limits::WRITING_FOR) + 1.0);
    harness.advance(0.1);
    assert!(offered(&harness));
}

#[test]
fn sending_the_message_lets_the_update_through() {
    let desk = Desk::default();
    let mut harness = desk.open();
    type_text(&mut harness, "Done");
    harness.change(|app| {
        let delivery = super::super::Delivery::Queue;
        update(app, Msg::Send { thread_id: THREAD, delivery });
    });
    assert!(!is_writing(harness.state()));
    assert!(harness.has(&keys::input(THREAD)));
}

/// Failure this guards: the text of a queued message being edited was taken
/// for the chat's own unsent message, and came back as one after a restart
/// while the message was still in the queue.
#[test]
fn a_queued_message_being_edited_is_not_kept_as_the_unsent_one() {
    let scratch = Scratch::new("drafts-editing");
    let path = file(&scratch);
    let desk = Desk::default();
    desk.queue(&["First"]);
    let mut harness = start(&desk, &path);
    type_text(&mut harness, "Half a thought");
    harness.click(&keys::queued_action(1, keys::EDIT));
    super::refresh(&mut harness);
    type_text(&mut harness, ", changed");
    assert_eq!(draft(&harness), "First, changed");
    assert!(is_writing(harness.state()));
    harness.press(Key::Up, Mods::NONE);
    assert_eq!(draft(&harness), "First, changed");
    harness.change(flush_prefs);
    drop(harness);

    assert_eq!(draft(&start(&desk, &path)), "Half a thought");
    assert_eq!(desk.queued(), ["First"]);
}
