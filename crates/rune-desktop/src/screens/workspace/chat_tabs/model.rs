//! What the tabs show, worked out from state.

use super::super::chat::{Chat, Load};
use super::super::{ChatSummary, alerts, chats};
use super::{background, stopped};
use crate::domain::alerts::Mark;
use crate::domain::chat::tab::own_title;
use crate::domain::chat::{Generation, TabFacts};
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::chat::waiting;
use crate::state::AppState;
use crate::strings::chat_tabs as copy;

/// The name the daemon knows a workspace by.
#[must_use]
pub fn name_of(app: &AppState, workspace: WorkspaceId) -> Option<String> {
    let mut listed = app.inventory.workspaces().iter();
    listed.find_map(|facts| (facts.id == workspace).then(|| facts.name.clone()))
}

#[must_use]
pub fn id_of(app: &AppState, workspace: &str) -> Option<WorkspaceId> {
    app.inventory.workspace(workspace).map(|facts| facts.id)
}

/// The workspace in the pane with focus.
#[must_use]
pub fn focused(app: &AppState) -> Option<WorkspaceId> {
    app.nav.workspace().and_then(|name| id_of(app, name))
}

/// The open chats of a workspace, in the daemon's order.
#[must_use]
pub fn open_chats(app: &AppState, workspace: WorkspaceId) -> &[ChatSummary] {
    let chats = app.screens.workspace.chats.get(&workspace);
    chats.map_or(&[], |chats| chats.threads.as_slice())
}

/// The chat a workspace's pane is on.
#[must_use]
pub fn selected(app: &AppState, workspace: WorkspaceId) -> Option<&ChatSummary> {
    let chats = app.screens.workspace.chats.get(&workspace)?;
    chats::selected(app, chats, workspace)
}

/// What a chat with this title is called: its own name, or the one name
/// for a chat that has none yet.
#[must_use]
pub fn named(title: &str) -> &str {
    own_title(title, copy::NEW_CHAT).unwrap_or(copy::NEW_CHAT)
}

/// Whether the workspace's open file is what its chat panel shows.
#[must_use]
pub fn file_showing(app: &AppState, workspace: WorkspaceId, name: &str) -> bool {
    let state = &app.screens.workspace;
    state.file_tab.tab(name).open.is_some() && !state.chat_tabs.file_behind.contains(&workspace)
}

fn read(app: &AppState, chat: ChatId) -> Option<&Chat> {
    app.screens.workspace.chat.chat(chat.0)
}

/// What a chat's agent is doing. A chat the timeline has not opened is
/// known from what was read for its tab alone.
#[must_use]
pub fn generation(app: &AppState, chat: ChatId) -> Generation {
    read(app, chat).map_or_else(|| background::generation(app, chat), Chat::generation)
}

/// How many messages wait in a chat's queue.
#[must_use]
pub fn queued(app: &AppState, chat: ChatId) -> usize {
    read(app, chat).map_or_else(|| background::queued(app, chat), |chat| waiting(&chat.queue).count())
}

/// Whether a chat's agent waits on an answer. A chat that has been read
/// knows; for one that has not, the daemon's announcement is all there is.
#[must_use]
pub fn needs_input(app: &AppState, chat: ChatId) -> bool {
    let announced = app.screens.workspace.chat_tabs.asked.contains(&chat);
    match read(app, chat) {
        Some(read) if read.load == Load::Ready => !read.interactions.is_empty(),
        Some(read) => announced || !read.interactions.is_empty(),
        None => announced,
    }
}

/// The open chats of the named workspace whose agents wait on an answer.
#[must_use]
pub fn asking_in(app: &AppState, workspace: &str) -> Vec<i64> {
    let open = id_of(app, workspace).map_or(&[][..], |id| open_chats(app, id));
    open.iter()
        .filter(|chat| needs_input(app, chat.id))
        .map(|chat| chat.id.0)
        .collect()
}

#[must_use]
pub fn facts(app: &AppState, chat: ChatId, showing: bool) -> TabFacts {
    TabFacts {
        showing,
        needs_input: needs_input(app, chat),
        finished: alerts::mark(app, chat.0) == Some(Mark::Finished),
        stopped: stopped::cause(app, chat),
        generation: generation(app, chat),
    }
}

/// A new chat that has nothing in it yet: where the intro is drawn.
#[must_use]
pub fn is_blank(app: &AppState, chat: ChatId) -> bool {
    read(app, chat)
        .is_some_and(|chat| chat.load == Load::Ready && chat.is_empty() && !chat.has_pending_plan())
}

/// The open workspace a chat is a tab of. The chat of an Archductor is not
/// in any.
#[must_use]
pub fn workspace_of(app: &AppState, chat: ChatId) -> Option<WorkspaceId> {
    let mut listed = app.screens.workspace.chats.iter();
    listed.find_map(|(workspace, chats)| {
        chats.threads.iter().any(|thread| thread.id == chat).then_some(*workspace)
    })
}

/// The subagent on show in place of `chat`, by the card it works under.
#[must_use]
pub fn subagent_showing(app: &AppState, chat: ChatId) -> Option<&str> {
    let subagents = app.screens.workspace.chat_tabs.subagents.get(&chat)?;
    subagents.showing.as_deref()
}

/// The element key of a subagent's tab.
#[must_use]
pub fn subagent_key(row: &str) -> String {
    format!("chat-tab-subagent-{row}")
}

/// The element key of a chat's tab.
#[must_use]
pub fn tab_key(chat: ChatId) -> String {
    format!("chat-tab-{}", chat.0)
}

/// The element key of the shell a chat's tab is drawn in: the tab and its
/// close button.
#[must_use]
pub fn shell_key(chat: ChatId) -> String {
    format!("chat-tab-slot-{}", chat.0)
}
