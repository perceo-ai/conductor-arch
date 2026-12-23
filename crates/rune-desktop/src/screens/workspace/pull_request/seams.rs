//! Where this package meets ones that have not landed. Each function is a
//! stand-in with the shape the real thing will have; swap the body when the
//! named package merges.

use crate::domain::{ChatId, WorkspaceId};
use crate::state::AppState;
use crate::update::save_prefs;

/// The agent a new chat starts on when the person has not chosen one.
/// replace with WP-11's default agent, which comes from the daemon's
/// agent registry.
const FALLBACK_AGENT: &str = "codex";

/// The workspace on screen. replace with WP-07's panes: with a split there
/// are two, and each has its own strip.
#[must_use]
pub fn shown_workspace(app: &AppState) -> Option<&str> {
    app.nav.workspace()
}

/// The chat the workspace was last showing: where a request to the agent
/// goes. WP-12's chat tabs write this as the person switches tabs.
#[must_use]
pub fn selected_chat(app: &AppState, workspace: WorkspaceId) -> Option<i64> {
    app.prefs
        .view(&app.daemon.identity())
        .last_chats
        .get(&workspace)
        .map(|chat| chat.0)
}

/// Make `chat` the one the workspace shows, so the person lands on the
/// request they just made. WP-12's chat tabs read this.
pub fn select_chat(app: &mut AppState, workspace: WorkspaceId, chat: i64) {
    let daemon = app.daemon.identity();
    let previous = app
        .prefs
        .view_mut(&daemon)
        .last_chats
        .insert(workspace, ChatId(chat));
    if previous != Some(ChatId(chat)) {
        save_prefs(app);
    }
}

/// The agent a chat created for a request starts on.
#[must_use]
pub fn new_chat_agent(app: &AppState) -> String {
    app.prefs
        .chat
        .default_model
        .as_ref()
        .map_or_else(|| FALLBACK_AGENT.to_owned(), |choice| choice.agent.clone())
}
