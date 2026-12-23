//! A chat's pane: loading, failed, empty, or the list with its rail.

use rune::{El, col, row};
use rune_kit::Button;

use super::state::{Chat, Load};
use super::update::{Msg, update};
use super::{list, rail};
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons};

/// Draw chat `thread_id`. Send [`Msg::Show`] (or select it in a workspace)
/// first, so there is something to draw.
#[must_use]
pub fn view(app: &AppState, ui: &Ui, thread_id: i64) -> El {
    let Some(chat) = app.screens.workspace.chat.chat(thread_id) else {
        return loading(ui);
    };
    match &chat.load {
        Load::Failed(reason) => failed(ui, thread_id, reason),
        Load::Pending if chat.is_empty() => loading(ui),
        // `stand-in`: replace with WP-12 chat intro.
        Load::Ready if chat.is_empty() => ui::empty_state(
            ui,
            &icons::CIRCLE_DASHED,
            copy::EMPTY_TITLE,
            copy::EMPTY_DETAIL,
        )
        .key("chat-empty"),
        Load::Pending | Load::Ready => timeline(ui, chat),
    }
}

fn timeline(ui: &Ui, chat: &Chat) -> El {
    let mut pane = row()
        .key(format!("chat-{}", chat.thread_id))
        .w_full()
        .h_full()
        .child(list::view(ui, chat));
    if let Some(rail) = rail::view(&ui.theme, chat) {
        pane = pane.child(rail);
    }
    pane
}

/// The pane while a chat, or the list of chats, is being read.
#[must_use]
pub fn loading(ui: &Ui) -> El {
    col()
        .key("chat-loading")
        .w_full()
        .h_full()
        .center()
        .role("status")
        .child(ui::label(copy::LOADING, typography::SMALL, ui.theme.text.label))
}

fn failed(ui: &Ui, thread_id: i64, reason: &str) -> El {
    let retry = Button::new(copy::RETRY)
        .on_press(move |app: &mut AppState| update(app, Msg::Retry { thread_id }))
        .build(&ui.kit)
        .key("chat-retry");
    col()
        .key("chat-failed")
        .w_full()
        .h_full()
        .center()
        .gap(space::LG)
        .padding(space::XXL)
        .role("alert")
        .child(ui::label(copy::LOAD_FAILED_TITLE, typography::HEADING, ui.theme.text.heading))
        .child(
            ui::label(&copy::load_failed_detail(reason), typography::SMALL, ui.theme.text.label)
                .wrap(),
        )
        .child(retry)
}
