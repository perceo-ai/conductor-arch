//! The workspace pane: the selected chat, with the terminal dock under it.

use rune::{El, col};

use super::chat::{self, Load};
use super::terminal;
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &Ui) -> El {
    let chats = &app.screens.workspace.chat;
    let threads = app.nav.workspace().and_then(|name| chats.threads(name));
    // `stand-in`: replace with WP-12 chat tabs, which choose the chat.
    let pane = match (threads.and_then(|threads| threads.selected), threads) {
        (Some(thread_id), _) => chat::view(app, ui, thread_id),
        (None, Some(threads)) => match &threads.load {
            Load::Pending => chat::loading(ui),
            Load::Ready => ui::empty_state(
                ui,
                &icons::CIRCLE_DASHED,
                copy::NO_CHAT_TITLE,
                copy::NO_CHAT_DETAIL,
            )
            .key("workspace-no-chat"),
            Load::Failed(reason) => ui::empty_state(
                ui,
                &icons::CIRCLE_DASHED,
                copy::LOAD_FAILED_TITLE,
                &copy::load_failed_detail(reason),
            )
            .key("workspace-chats-failed"),
        },
        (None, None) => chat::loading(ui),
    };
    let pane = col()
        .key("workspace-screen")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(pane);
    let page = col().w_full().h_full().child(pane);
    match app.nav.workspace() {
        Some(workspace) => page.child(terminal::view(app, ui, workspace)),
        None => page,
    }
}
