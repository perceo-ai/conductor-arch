//! The chat's commands: find in chat and approve plan. Both act on the
//! chat in the pane with focus.

use rune::Tx;

use super::update::chats;
use super::{find, prompts};
use crate::commands::CommandId;
use crate::domain::chat::ask;
use crate::state::AppState;

/// Whether `command` has something to act on in chat `thread_id`.
#[must_use]
pub fn can_run(app: &AppState, thread_id: Option<i64>, command: CommandId) -> bool {
    let Some(chat) = thread_id.and_then(|id| app.screens.workspace.chat.chat(id)) else {
        return false;
    };
    match command {
        CommandId::FindInChat => true,
        CommandId::ApprovePlan => {
            ask::plan(&chat.interactions).is_some() && chat.prompt.sending.is_none()
        }
        _ => false,
    }
}

pub fn run_command(app: &mut AppState, thread_id: Option<i64>, command: CommandId, tx: &mut Tx) {
    let Some(thread_id) = thread_id.filter(|id| chats(app).chats.contains_key(id)) else {
        return;
    };
    match command {
        CommandId::FindInChat => find::open(app, thread_id, tx),
        CommandId::ApprovePlan => {
            prompts::update(app, prompts::Msg::ApprovePlan { thread_id });
        }
        _ => {}
    }
}
