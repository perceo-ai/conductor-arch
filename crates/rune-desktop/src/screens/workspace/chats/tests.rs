//! A pane's list of chats against answers that arrive late.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};

use super::focused;
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::chat_tabs;
use crate::state::Route;
use crate::testing::{FakeDaemon, Harness, fixtures};

const WORKSPACE: WorkspaceId = WorkspaceId(1);
/// The id the daemon gives the chat it makes.
const MADE: i64 = 40;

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

/// A daemon whose first workspace lists `listed`, whatever it has made
/// since: the test says when the list catches up.
fn daemon(listed: &Arc<Mutex<Vec<ArchcarChatThread>>>) -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let served = Arc::clone(listed);
    daemon.respond(move |request| match request {
        ArchcarRequest::ListChatThreads { workspace } => Some(ArchcarResponse::ChatThreads {
            workspace: workspace.clone(),
            threads: served.lock().unwrap_or_else(PoisonError::into_inner).clone(),
        }),
        ArchcarRequest::CreateChatThread { .. } => Some(ArchcarResponse::ChatThreadCreated {
            thread: thread(MADE, "New chat"),
        }),
        _ => None,
    });
    daemon
}

#[test]
fn a_chat_opened_while_the_list_is_out_keeps_its_pane() {
    let listed = Arc::new(Mutex::new(vec![thread(1, "Retry queue"), thread(2, "Logs")]));
    let mut app = Harness::builder()
        .daemon(daemon(&listed))
        .route(Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        })
        .start();
    assert_eq!(focused(app.state()), Some(1));

    // A read of the chats goes out, and before it answers the person opens
    // a chat. The daemon read its list before that chat existed.
    app.change(|state| {
        state.daemon.park();
        super::reload(state);
        chat_tabs::update(
            state,
            chat_tabs::Msg::New {
                workspace: WORKSPACE,
                agent: None,
            },
        );
    });
    assert!(app.state().daemon.release_newest(), "the new chat is asked for");
    app.settle();
    assert_eq!(focused(app.state()), Some(MADE), "the new chat is on show");

    // The read from before it lands, without the new chat in it.
    assert!(app.state().daemon.release_oldest());
    app.settle();
    assert_eq!(
        focused(app.state()),
        Some(MADE),
        "an answer written before the chat existed does not take the pane off it"
    );
    let daemon = app.state().daemon.identity();
    assert_eq!(
        app.state().prefs.view(&daemon).last_chats.get(&WORKSPACE),
        Some(&ChatId(MADE)),
        "and it is still remembered"
    );

    // The daemon's list catches up, and the read sent after it says so.
    listed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(thread(MADE, "New chat"));
    while app.state().daemon.release_oldest() {
        app.settle();
    }
    app.settle();
    assert_eq!(focused(app.state()), Some(MADE));
    let ids: Vec<i64> = app.state().screens.workspace.chats[&WORKSPACE]
        .threads
        .iter()
        .map(|chat| chat.id.0)
        .collect();
    assert_eq!(ids, [1, 2, MADE]);
}
