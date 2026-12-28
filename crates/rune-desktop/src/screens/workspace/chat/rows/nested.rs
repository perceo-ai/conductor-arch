//! A subagent's rows, inside the card that started it: the newest window,
//! with a button for the ones before.

use rune::{El, Tx, col, el};
use rune_kit::{Button, ButtonVariant};

use super::super::cards::{Msg, update};
use super::super::keys;
use super::{Ctx, article, content};
use crate::domain::chat::Row;
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::chat_cards as copy;
use crate::theme::{size, space};

/// The rows inside the open card, beside a line that closes it. The line is
/// for the pointer: the card's own button does the same for the keyboard and
/// a screen reader.
pub fn view(ctx: Ctx<'_>, parent: &Row) -> El {
    let thread_id = ctx.chat.thread_id;
    let row = parent.id.clone();
    let line = el()
        .absolute(0.0, 0.0)
        .w(space::LG)
        .h_full()
        .border_sides([0.0, 0.0, 0.0, size::BORDER], ctx.theme.border.hairline.into())
        .hover_fill(ctx.theme.overlay.hover_soft.into())
        .a11y_hidden()
        .on_press(move |app: &mut AppState| {
            update(app, Msg::SetOpen { thread_id, row: row.clone(), open: false });
        })
        .key(keys::nested_line(&parent.id));
    col()
        .w_full()
        .child(line)
        .child(list(ctx, parent).pl(space::LG))
}

/// The newest window of the subagent's rows.
pub fn list(ctx: Ctx<'_>, parent: &Row) -> El {
    let shown = ctx.chat.cards.nested_shown(parent);
    let hidden = parent.children.len().saturating_sub(shown);
    let mut list = col()
        .w_full()
        .gap(space::SM)
        .role("group")
        .label(copy::NESTED_LABEL);
    if hidden > 0 {
        let thread_id = ctx.chat.thread_id;
        let row = parent.id.clone();
        let more = Button::new(copy::show_earlier_actions(hidden))
            .variant(ButtonVariant::Ghost)
            .on_press(move |app: &mut AppState, _: &mut Tx| {
                update(app, Msg::ShowEarlierActions { thread_id, row: row.clone() });
            })
            .build(ctx.kit)
            .key(keys::earlier_actions(&parent.id));
        list = list.child(col().items_start().child(handoff::to_message_field(thread_id, more)));
    }
    for child in parent.children.iter().skip(hidden) {
        list = list.child(article(child).key(keys::row(&child.id)).child(content(ctx, child)));
    }
    list
}
