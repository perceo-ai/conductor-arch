//! The parity sweep (WP-30A): chat tab behavior in PARITY.md §1.4 that the
//! package's own tests did not drive. Each test names the row it proves in
//! `docs/rune/WP-30-CHECKLIST.md`.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::archcar::harness_contract::ProviderInteractionKind;

use super::super::turn_footer::menu_key;
use super::super::run_command;
use super::{NEXT, TALKED, open, shown, tab, thread};
use crate::commands::CommandId;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::Route;
use crate::strings::chat_tabs as copy;
use crate::testing::chat::interaction;
use crate::testing::fixtures;

fn two() -> Vec<archductor_core::archcar::protocol::ArchcarChatThread> {
    vec![thread(TALKED, "Retry queue"), thread(8, "Flaky sync test")]
}

/// Chat tabs: "labels from the daemon".
#[test]
fn a_chat_the_daemon_renames_is_renamed_on_its_tab() {
    let (mut harness, _) = open(two());
    let name = |harness: &crate::testing::Harness| harness.tree().find(&tab(8)).unwrap().name.clone();
    assert_eq!(name(&harness).as_deref(), Some("Flaky sync test"));
    harness.emit(ArchcarEvent::ChatThreadRenamed {
        thread_id: 8,
        title: "Sync test, second try".to_owned(),
    });
    assert_eq!(name(&harness).as_deref(), Some("Sync test, second try"));
    assert!(harness.has_text("Sync test, second try"), "{:?}", harness.texts());
}

/// Chat tabs: the "needs input" dot, from the daemon's own events.
#[test]
fn an_ask_in_a_chat_behind_marks_its_tab_until_it_is_answered() {
    let (mut harness, _) = open(two());
    assert_eq!(shown(&harness), Some(TALKED));
    let ask = interaction(
        "ask-1",
        fixtures::FIRST_WORKSPACE,
        8,
        ProviderInteractionKind::Permission,
        "Run cargo test",
        "",
    );
    harness.emit(ArchcarEvent::ProviderInteractionRequested { interaction: ask.clone() });
    let tree = harness.tree();
    let name = tree.find(&tab(8)).unwrap().name.clone().unwrap_or_default();
    assert_eq!(name, "Flaky sync test, needs your answer");
    assert!(harness.has("chat-tab-mark-8"), "{:?}", harness.keys());

    harness.emit(ArchcarEvent::ProviderInteractionResolved { interaction: ask });
    let tree = harness.tree();
    let name = tree.find(&tab(8)).unwrap().name.clone().unwrap_or_default();
    assert!(!name.contains("needs your answer"), "{name}");
}

/// Chat tabs: the new-chat command (Mod+T) acts on the pane in front.
#[test]
fn the_new_chat_command_opens_a_chat_in_the_pane_in_front() {
    let (mut harness, chats) = open(two());
    harness.change(|state| run_command(state, CommandId::NewChat));
    assert_eq!(chats.open(), [TALKED, 8, NEXT]);
    assert_eq!(shown(&harness), Some(NEXT));
}

/// Fork: "to a new tab or a new workspace".
#[test]
fn forking_into_a_workspace_goes_to_it_on_the_forked_chat() {
    let (mut harness, _) = open(two());
    harness.daemon.respond(|request| match request {
        ArchcarRequest::ForkChatThread { new_workspace: Some(_), .. } => {
            Some(ArchcarResponse::ChatThreadForked {
                thread: thread(NEXT, "Retry queue (fork)"),
                workspace: fixtures::SECOND_WORKSPACE.to_owned(),
                created_workspace: true,
                copied_messages: 4,
            })
        }
        _ => None,
    });
    let menu = menu_key(TALKED, "item-10");
    harness.click(&format!("{menu}-trigger"));
    harness.click(&format!("{menu}-fork-workspace"));
    let asked = harness.daemon.requests().into_iter().find_map(|request| match request {
        ArchcarRequest::ForkChatThread {
            thread_id,
            through_timeline_seq,
            new_workspace,
            ..
        } => Some((thread_id, through_timeline_seq.is_some(), new_workspace.is_some())),
        _ => None,
    });
    assert_eq!(asked, Some((TALKED, true, true)));
    let state = harness.state();
    let name = fixtures::SECOND_WORKSPACE.to_owned();
    assert_eq!(state.nav.current(), &Route::Workspace { name });
    let remembered = &state.prefs.view(&state.daemon.identity()).last_chats;
    assert_eq!(remembered.get(&WorkspaceId(2)), Some(&ChatId(NEXT)));
    let toasts = state.overlays.toasts.messages().join("|");
    assert!(toasts.contains(&copy::forked_into("Sidebar Polish")), "{toasts}");
}
