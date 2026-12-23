//! Where this package meets ones that have not landed, and the choices it
//! had to take a side on. Each is one item here, so changing one is one edit.

use super::model;
use crate::domain::WorkspaceId;
use crate::state::AppState;

/// The agent a new chat runs when nothing else says: Electron's default.
/// replace with WP-11's composer, which passes the agent a person picked
/// through `Msg::New { agent: Some(..) }`.
const FALLBACK_AGENT: &str = "codex";

/// Owner decision (PARITY 3.5, confirmations): closing a chat only sets it
/// aside, so it asks first only while the agent is working. `false` never
/// asks, as Electron did.
pub const CONFIRM_CLOSING_A_WORKING_CHAT: bool = true;

/// The agent a new chat in `workspace` starts on: the one this device's new
/// chats use, else the one the chat on show runs, else the fallback.
#[must_use]
pub fn new_chat_agent(app: &AppState, workspace: WorkspaceId) -> String {
    let remembered = app.prefs.chat.default_model.as_ref();
    remembered.map(|choice| choice.agent.clone()).unwrap_or_else(|| {
        model::selected(app, workspace)
            .map_or_else(|| FALLBACK_AGENT.to_owned(), |chat| chat.agent.to_string())
    })
}
