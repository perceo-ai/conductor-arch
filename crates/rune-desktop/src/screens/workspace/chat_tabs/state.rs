//! What the chat tabs hold. Lives at `app.screens.workspace.chat_tabs`.
//!
//! Everything here is about this window, not about the chats themselves:
//! the daemon owns those, and they are read through `chats` and `chat`.

use std::collections::{BTreeMap, BTreeSet};

use super::{at_work, background, context, stopped};
use crate::domain::chat::ThreadFacts;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::Resource;

/// A fork into a new workspace, waiting for the daemon to list it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    pub workspace: String,
    pub chat: ChatId,
}

#[derive(Default)]
pub struct State {
    /// The closed chats of each open workspace, newest first.
    pub closed: BTreeMap<WorkspaceId, Resource<Vec<ThreadFacts>>>,
    /// Workspaces with a new chat on its way.
    pub starting: BTreeSet<WorkspaceId>,
    /// Why a workspace with no chat could not be given one.
    pub start_failed: BTreeMap<WorkspaceId, String>,
    /// Workspaces whose open file is behind a chat: still in its tab, not
    /// on show.
    pub file_behind: BTreeSet<WorkspaceId>,
    /// Chats whose agent asked something, as announced. Only consulted for
    /// a chat that has not been read; one that has knows its own questions.
    pub asked: BTreeSet<ChatId>,
    /// The agent and queue of each chat the timeline has not opened.
    pub background: background::State,
    /// What every live agent session is doing, for the sidebar's rows.
    pub at_work: at_work::State,
    /// Which chats stopped and wait for a person.
    pub stopped: stopped::State,
    /// Chats with a fork on its way.
    pub forking: BTreeSet<ChatId>,
    pub landing: Option<Landing>,
    /// What a new chat can start with, and what was picked.
    pub context: context::State,
    /// A tab to bring into view on the next frame.
    pub reveal: Option<String>,
}
