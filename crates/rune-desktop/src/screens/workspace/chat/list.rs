//! The scrolling list of a chat's rows. Only rows near the view are built
//! and laid out; the rest are an estimated height until someone scrolls to
//! them.

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use rune::{El, GrowthSpec, ScrollPos, ScrollSpec, Tx, col};
use rune_kit::{Button, ButtonVariant};

use super::super::chat_tabs::{self, turn_footer};
use super::state::Chat;
use super::rows::{self, Ctx, transcript};
use super::{estimate, find, frame, keys, loader, prompts};
use crate::domain::ChatId;
use crate::screens::workspace::composer::{handoff, quote};
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::theme::{size, space};
use crate::ui::Ui;

fn chat(app: &AppState, thread_id: i64) -> Option<&Chat> {
    app.screens.workspace.chat.chat(thread_id)
}

/// The viewport: "Show earlier messages", the rows, a plan waiting for
/// approval, then the loader. `approve_keys` is the shortcut that approves
/// a plan.
#[must_use]
pub fn view(ui: &Ui, chat: &Chat, approve_keys: Option<&str>) -> El {
    let thread_id = chat.thread_id;
    let mut column = col()
        .w_full()
        .max_w(size::CHAT_COLUMN)
        .px(space::PAGE)
        .py(space::XL);
    if chat.withheld > 0 {
        column = column.child(show_earlier(ui, chat));
    }
    column = column.child(self::rows(ui, chat));
    column = column.children(prompts::plan_card(ui, chat, approve_keys));
    if let Some(loader) = loader::view(&ui.theme, chat.generation(), chat.slow_start) {
        column = column.child(loader);
    }
    col()
        .key(keys::scroll(thread_id))
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .role("log")
        .label(copy::LOG_LABEL)
        .on_scroll_offset_state(move |app: &mut AppState, position: ScrollPos, tx: &mut Tx| {
            frame::scrolled(app, thread_id, position, tx);
        })
        .child(column)
}

fn show_earlier(ui: &Ui, chat: &Chat) -> El {
    let thread_id = chat.thread_id;
    let button = Button::new(copy::show_earlier(chat.withheld))
        .variant(ButtonVariant::Ghost)
        .on_press(move |_: &mut AppState, tx: &mut Tx| frame::show_earlier(thread_id, tx))
        .build(&ui.kit)
        .key(format!("chat-show-earlier-{thread_id}"));
    col()
        .w_full()
        .items_center()
        .pb(space::LG)
        .no_scroll_anchor()
        .child(handoff::to_message_field(thread_id, button))
}

fn rows(ui: &Ui, chat: &Chat) -> El {
    // The row builder outlives this frame's `Ui`, so it keeps its own
    // theme and kit.
    let theme = ui.theme;
    let kit = Rc::new(theme.kit());
    let thread_id = chat.thread_id;
    let list = col()
        .key(keys::rows(thread_id))
        .w_full()
        .selection_group(true)
        .selection_menu(
            |_: &AppState, context, menu| quote::offer(context.text(), menu),
            move |app: &mut AppState, item, context, tx: &mut Tx| {
                quote::picked(app, thread_id, item, context.text(), tx);
            },
        )
        .growth(GrowthSpec::default())
        .virtual_rows(
            chat.len(),
            size::CHAT_EVENT_ROW,
            move |app: &AppState, index: usize| -> Cow<'_, str> {
                let id = self::chat(app, thread_id)
                    .and_then(|chat| chat.row(index))
                    .map_or("", |row| row.id.as_str());
                Cow::Owned(keys::row(id))
            },
            move |app: &AppState, index: usize| {
                let Some(chat) = self::chat(app, thread_id) else {
                    return rune::el();
                };
                let Some(this) = chat.row(index) else {
                    return rune::el();
                };
                let previous = index.checked_sub(1).and_then(|above| chat.row(above));
                let ctx = Ctx {
                    theme: &theme,
                    kit: &kit,
                    chat,
                    copied: &app.overlays.copied,
                    pull_requests: app.inventory.pull_requests(),
                    tabs: chat_tabs::has_tabs(app, ChatId(thread_id)),
                };
                let drawn = rows::view(ctx, this, previous);
                // WP-13: the match find in chat is on is set apart.
                let current = chat.find.is_current(&this.id);
                let drawn = if current { find::mark(&theme, drawn) } else { drawn };
                // The time and the menu under the answer that ends a turn.
                let drawn = turn_footer::attach(app, &theme, &kit, chat, index, drawn);
                // WP-13: the match, or the one find left, can take the
                // keyboard. Last, so it is the element the list keys.
                if current || chat.find.is_landing(&this.id) {
                    find::landing(drawn)
                } else {
                    drawn
                }
            },
        )
        .virtual_rows_version(chat.keys_version)
        .virtual_rows_append_only()
        .virtual_row_estimates(move |app: &AppState, index: usize| {
            self::chat(app, thread_id)
                .and_then(|chat| chat.row(index))
                .map(estimate::height)
        })
        .on_visible_rows(move |app: &mut AppState, visible: Range<usize>| {
            frame::visible_rows(app, thread_id, &visible)
        });
    match chat.cards.transcript() {
        Some(texts) => list.virtual_document_copy(chat.keys_version, move |range| {
            transcript::copied(&texts, range)
        }),
        None => list,
    }
}
