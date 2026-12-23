//! The chat a pane shows: the real timeline, and what stands in for it.

use crate::state::Route;
use crate::strings::chat as copy;
use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, Harness, fixtures};

fn route() -> Route {
    Route::Workspace {
        name: fixtures::FIRST_WORKSPACE.to_owned(),
    }
}

#[test]
fn renders_its_chat() {
    let chat = FakeChat::conversation(fixtures::FIRST_WORKSPACE, 7, 3);
    let mut harness = Harness::builder().daemon(chat.daemon()).route(route()).start();
    assert!(harness.snapshot("workspace-dark").exists());
    let tree = harness.dump_tree("workspace");
    assert!(tree.find("chat-scroll-7").is_some(), "{:?}", harness.keys());
    harness.assert_accessible();
}

#[test]
fn a_workspace_with_no_chat_says_so() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        archductor_core::archcar::protocol::ArchcarRequest::ListChatThreads { workspace } => Some(
            archductor_core::archcar::protocol::ArchcarResponse::ChatThreads {
                workspace: workspace.clone(),
                threads: Vec::new(),
            },
        ),
        _ => None,
    });
    let mut harness = Harness::builder().daemon(daemon).route(route()).start();
    assert!(harness.has("workspace-no-chat"), "{:?}", harness.keys());
    assert!(harness.has_text(copy::NO_CHAT_TITLE));
    assert!(harness.snapshot("workspace-no-chat-dark").exists());
    harness.assert_accessible();
}

#[test]
fn a_workspace_whose_chats_cannot_be_listed_says_so() {
    // The plain fake daemon has no answer for the list of chats.
    let harness = Harness::builder().route(route()).start();
    assert!(harness.has("workspace-chats-failed"), "{:?}", harness.keys());
    assert!(harness.has_text(copy::LOAD_FAILED_TITLE));
    harness.assert_accessible();
}
