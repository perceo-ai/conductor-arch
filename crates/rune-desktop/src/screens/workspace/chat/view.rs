//! A chat's pane: loading, failed, empty, or the list with its rail.

use rune::{El, col, row};
use rune_kit::Button;

use super::super::chat_tabs::turn_footer;
use super::state::{Chat, Load};
use super::update::{Msg, update};
use super::{find, list, prompts, rail};
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons};

/// Draw chat `thread_id`. Name it to [`showing`](super::showing) the same
/// frame, so it is read.
#[must_use]
pub fn view(app: &AppState, ui: &mut Ui, thread_id: i64) -> El {
    let Some(chat) = app.screens.workspace.chat.chat(thread_id) else {
        return loading(ui);
    };
    match &chat.load {
        Load::Failed(reason) => failed(ui, thread_id, reason),
        Load::Pending if chat.is_empty() => loading(ui),
        // `stand-in`: replace with WP-12 chat intro. A plan waiting is
        // drawn with the rows, so a chat holding only a plan is not empty.
        Load::Ready if chat.is_empty() && !chat.has_pending_plan() => ui::empty_state(
            ui,
            &icons::CIRCLE_DASHED,
            copy::EMPTY_TITLE,
            copy::EMPTY_DETAIL,
        )
        .key("chat-empty"),
        Load::Pending | Load::Ready => timeline(app, ui, chat),
    }
}

fn timeline(app: &AppState, ui: &mut Ui, chat: &Chat) -> El {
    turn_footer::menus(app, ui, chat);
    let ui = &*ui;
    let approve_keys = prompts::approve_keys(app);
    let mut pane = row()
        .w_full()
        .h_full()
        .child(list::view(ui, chat, approve_keys.as_deref()));
    if let Some(rail) = rail::view(&ui.theme, chat) {
        pane = pane.child(rail);
    }
    // The find bar sits over the rows and an ask under them: answering it
    // is the next thing the reader does, so it is nearest the composer.
    col()
        .key(format!("chat-{}", chat.thread_id))
        .w_full()
        .h_full()
        .children(find::view(ui, chat))
        // The rows take what the bar and the banner leave.
        .child(col().w_full().grow(1.0).min_h(0.0).child(pane))
        .children(prompts::banner(ui, chat))
}

fn loading(ui: &Ui) -> El {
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
        .child(handoff::to_message_field(thread_id, retry))
}
