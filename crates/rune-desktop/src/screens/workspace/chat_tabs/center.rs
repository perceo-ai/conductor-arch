//! The chat panel of a pane: the strip, and under it whichever of the diff,
//! the open file and the chat is on show.

use rune::{El, col};
use rune_kit::Button;

use super::super::model::{ChatLine, Pane};
use super::super::{chat as timeline, composer, file_tab, review};
use super::update::{Msg, update};
use super::{intro, model, strip};
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::strings::workspace as pane_copy;
use crate::theme::{space, typography};
use crate::ui::{Ui, label};

pub fn view(app: &AppState, ui: &mut Ui, pane: &Pane<'_>) -> El {
    let name = &pane.facts.name;
    let strip = strip::view(app, ui, pane);
    // An open diff takes the place of whatever tab is on show until it is
    // closed (WP-15); it has no tab of its own.
    let body = if let Some(diff) = review::center(app, ui, name) {
        diff
    } else if model::file_showing(app, pane.facts.id, name) {
        file_tab::view(app, ui, name).h_full()
    } else {
        chat(app, ui, pane)
    };
    col()
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .child(strip)
        .child(body.grow(1.0).min_h(0.0))
}

fn chat(app: &AppState, ui: &mut Ui, pane: &Pane<'_>) -> El {
    let workspace = pane.facts.id;
    let tabs = &app.screens.workspace.chat_tabs;
    match pane.chat {
        ChatLine::Showing(chat) => {
            // A subagent takes no messages, so there is no box to write in.
            if let Some(row) = model::subagent_showing(app, chat.id) {
                return timeline::subagent::view(app, ui, chat.id.0, row);
            }
            let said = if model::is_blank(app, chat.id) {
                intro::view(app, ui, pane, chat.id)
            } else {
                timeline::view(app, ui, chat.id.0)
            };
            // WP-11: what the person says next, under what has been said.
            let composer = composer::view(app, ui, chat.id.0);
            col()
                .w_full()
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .child(said.grow(1.0).min_h(0.0))
                .child(composer)
        }
        ChatLine::Loading => notice(ui, pane, pane_copy::CHATS_LOADING, "", None),
        ChatLine::Failed(reason) => notice(ui, pane, pane_copy::CHATS_FAILED, reason, None),
        ChatLine::None if tabs.starting.contains(&workspace) => {
            notice(ui, pane, copy::STARTING, "", None)
        }
        ChatLine::None => {
            let reason = tabs.start_failed.get(&workspace).map(String::as_str);
            let start = Button::new(copy::NEW_CHAT)
                .on_press(move |app: &mut AppState| {
                    update(
                        app,
                        Msg::New {
                            workspace,
                            agent: None,
                        },
                    );
                })
                .build(&ui.kit)
                .key(format!("chat-start-{}", workspace.0));
            notice(
                ui,
                pane,
                pane_copy::NO_CHATS,
                reason.unwrap_or(pane_copy::NO_CHATS_DETAIL),
                Some(start),
            )
        }
    }
}

/// What stands where the chat would be while there is none to show.
fn notice(ui: &Ui, pane: &Pane<'_>, title: &str, detail: &str, action: Option<El>) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .h_full()
        .center()
        .gap(space::MD)
        .padding(space::XXL)
        .child(
            label(title, typography::HEADING, theme.text.heading)
                .key(format!("pane-chat-{}", pane.facts.id.0)),
        )
        .child(label(detail, typography::SMALL, theme.text.label).wrap())
        .children(action)
        .role("status")
}
