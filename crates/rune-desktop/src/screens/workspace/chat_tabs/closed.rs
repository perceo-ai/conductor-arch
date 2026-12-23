//! The closed chats of a workspace: reading the list and bringing one back.
//!
//! Closing a chat only sets it aside, so everything listed here opens again
//! with its whole history. The list is read when a workspace's chats are
//! first listed, after every close and reopen here, and whenever events may
//! have been missed, so the menu opens on what is true without a wait.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::super::{ChatSummary, chats};
use super::update::show;
use super::model;
use crate::daemon::DaemonError;
use crate::domain::chat::ThreadFacts;
use crate::domain::WorkspaceId;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// Read the workspace's closed chats.
pub fn read(app: &mut AppState, workspace: WorkspaceId) {
    let Some(name) = model::name_of(app, workspace) else {
        return;
    };
    let closed = &mut app.screens.workspace.chat_tabs.closed;
    if !closed.entry(workspace).or_default().begin() {
        return;
    }
    let request = ArchcarRequest::ListClosedChatThreads { workspace: name };
    app.daemon.request(request, move |app, response| {
        let listed = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreads { threads, .. } => threads)
        });
        let listed = listed.map(|threads| {
            threads
                .into_iter()
                .map(ThreadFacts::from)
                .filter(|thread| !thread.open && !thread.agent.is_shell())
                .collect()
        });
        let closed = &mut app.screens.workspace.chat_tabs.closed;
        // Asked for again while this read was out: what came back is behind.
        if closed.entry(workspace).or_default().finish(listed) {
            read(app, workspace);
        }
    });
}

/// Read the list unless it has been read already.
pub fn read_once(app: &mut AppState, workspace: WorkspaceId) {
    let closed = &app.screens.workspace.chat_tabs.closed;
    let known = closed
        .get(&workspace)
        .is_some_and(|closed| closed.has_answered() || closed.is_reading());
    if !known {
        read(app, workspace);
    }
}

/// Bring a closed chat back and show it.
pub fn reopen(app: &mut AppState, workspace: WorkspaceId, chat: ThreadFacts) {
    let request = ArchcarRequest::ReopenChatThread { thread_id: chat.id };
    app.daemon.request(request, move |app, response| {
        let result =
            response.and_then(|response| expect_response!(response, ArchcarResponse::Ack => ()));
        match result {
            Ok(()) => reopened(app, workspace, &chat),
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let title = model::named(&chat.title);
                let toast = Toast::error(&copy::reopen_failed(title)).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        }
    });
}

fn reopened(app: &mut AppState, workspace: WorkspaceId, chat: &ThreadFacts) {
    let id = crate::domain::ChatId(chat.id);
    let summary = ChatSummary {
        id,
        title: chat.title.clone(),
        agent: chat.agent,
        model: chat.model.clone(),
        effort: chat.effort,
        fast: chat.fast,
    };
    chats::add(app, workspace, summary);
    show(app, workspace, id);
    // The daemon's order is by age, not by when a chat came back: read the
    // list so the tab sits where it belongs.
    chats::refresh(app, workspace);
    read(app, workspace);
}
