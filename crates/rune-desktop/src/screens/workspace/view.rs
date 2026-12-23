//! The workspace pane. For now it is the selected chat alone.

use rune::El;

use super::chat::{self, Load};
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &Ui) -> El {
    let chats = &app.screens.workspace.chat;
    let threads = app.nav.workspace().and_then(|name| chats.threads(name));
    // `stand-in`: replace with WP-12 chat tabs, which choose the chat.
    match threads.and_then(|threads| threads.selected) {
        Some(thread_id) => chat::view(app, ui, thread_id),
        None if threads.is_some_and(|threads| threads.load == Load::Ready) => ui::empty_state(
            ui,
            &icons::CIRCLE_DASHED,
            copy::NO_CHAT_TITLE,
            copy::NO_CHAT_DETAIL,
        )
        .key("workspace-no-chat"),
        None => chat::view(app, ui, 0),
    }
}
