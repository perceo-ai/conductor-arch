//! A subagent's work on its own, as a tab shows it.

use std::rc::Rc;

use rune::{El, ScrollSpec, col};

use super::rows::{self, Ctx};
use super::{keys, viewer};
use crate::domain::chat::card::subagent;
use crate::domain::chat::timeline;
use crate::state::AppState;
use crate::strings::chat_cards as copy;
use crate::strings::chat_tabs as tab_copy;
use crate::theme::{size, space};
use crate::ui::{self, Ui, icons};

/// Draw the work under row `row` of chat `thread_id`.
#[must_use]
pub fn view(app: &AppState, ui: &mut Ui, thread_id: i64, row: &str) -> El {
    let chat = app.screens.workspace.chat.chat(thread_id);
    let found = chat.and_then(|chat| Some((chat, timeline::find(&chat.rows, row)?)));
    let Some((chat, this)) = found else {
        return ui::empty_state(
            ui,
            &icons::CIRCLE_DASHED,
            copy::SUBAGENT_GONE,
            copy::SUBAGENT_GONE_DETAIL,
        );
    };
    // The timeline is not drawn behind this tab, so its pictures open here.
    viewer::view(app, ui, chat);
    let kit = Rc::new(ui.theme.kit());
    let ctx = Ctx {
        theme: &ui.theme,
        kit: &kit,
        chat,
        copied: &app.overlays.copied,
        pull_requests: app.inventory.pull_requests(),
        tabs: true,
    };
    col()
        .key(keys::subagent(row))
        .w_full()
        .h_full()
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .role("log")
        .label(tab_copy::subagent_tab_label(&subagent::task(&this.title)))
        .child(
            col()
                .w_full()
                .max_w(size::CHAT_COLUMN)
                .px(space::PAGE)
                .py(space::XL)
                .child(rows::subagent(ctx, this)),
        )
}
