//! Asking the agent: put a prompt the daemon writes into one of the
//! workspace's chats. The strip's actions and the review button both end
//! here, differing only in which prompt and what the chat is called.
//!
//! Runs off the UI thread, as one job: find or make the chat, have the
//! daemon write the prompt, make sure an agent session is there to read it,
//! queue it.

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarInputKind, ArchcarRequest, ArchcarResponse, WorkspaceGitAction,
};
use archductor_core::session_kind::SessionKind;

use crate::daemon::{DaemonError, Transport};
use crate::expect_response;

/// One request to the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub workspace: String,
    pub prompt: WorkspaceGitAction,
    pub input_kind: ArchcarInputKind,
    /// The chat to use if it is still open.
    pub preferred_chat: Option<i64>,
    /// What to call the chat made when the workspace has none, and the
    /// agent it starts on.
    pub new_chat_title: String,
    pub new_chat_agent: String,
}

/// The request is queued in this chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Queued {
    pub chat: i64,
}

pub fn ask(transport: &dyn Transport, request: &Request) -> Result<Queued, DaemonError> {
    let chat = chat_for(transport, request)?;
    let session = SessionKind::new(&chat.provider);
    let (prompt, visible_input) = expect_response!(
        transport.send(ArchcarRequest::GetWorkspaceGitActionPrompt {
            workspace: request.workspace.clone(),
            action: request.prompt,
            thread_id: Some(chat.id),
        })?,
        ArchcarResponse::WorkspaceGitActionPrompt { prompt, visible_input, .. } => (prompt, visible_input)
    )?;
    transport.send(ArchcarRequest::EnsureChatThreadSession {
        workspace: request.workspace.clone(),
        thread_id: chat.id,
        kind: session,
        harness: None,
    })?;
    transport.send(ArchcarRequest::QueueChatInput {
        thread_id: chat.id,
        input: prompt,
        visible_input: Some(visible_input),
        kind: request.input_kind.clone(),
        session_kind: session,
        verbatim: false,
        from_agent: false,
    })?;
    Ok(Queued { chat: chat.id })
}

/// The chat the request goes to: the preferred one, else the workspace's
/// first agent chat, else a new one. A terminal is not a chat.
fn chat_for(transport: &dyn Transport, request: &Request) -> Result<ArchcarChatThread, DaemonError> {
    let threads = expect_response!(
        transport.send(ArchcarRequest::ListChatThreads {
            workspace: request.workspace.clone(),
        })?,
        ArchcarResponse::ChatThreads { threads, .. } => threads
    )?;
    let mut agents: Vec<ArchcarChatThread> = threads
        .into_iter()
        .filter(|thread| SessionKind::new(&thread.provider) != SessionKind::SHELL)
        .filter(|thread| thread.archived_at.is_none())
        .collect();
    let preferred = agents
        .iter()
        .position(|thread| Some(thread.id) == request.preferred_chat)
        .unwrap_or(0);
    if preferred < agents.len() {
        return Ok(agents.swap_remove(preferred));
    }
    expect_response!(
        transport.send(ArchcarRequest::CreateChatThread {
            workspace: request.workspace.clone(),
            provider: request.new_chat_agent.clone(),
            title: request.new_chat_title.clone(),
        })?,
        ArchcarResponse::ChatThreadCreated { thread } => thread
    )
}
