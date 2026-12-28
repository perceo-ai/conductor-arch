//! A subagent's rows, inside the card that started it: the newest window,
//! with a button for the ones before.

use rune::{El, Tx, col};
use rune_kit::{Button, ButtonVariant};

use super::super::cards::{Msg, update};
use super::super::keys;
use super::{Ctx, article, content};
use crate::domain::chat::Row;
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::chat_cards as copy;
use crate::theme::{size, space};

pub fn view(ctx: Ctx<'_>, parent: &Row) -> El {
    let theme = ctx.theme;
    let shown = ctx.chat.cards.nested_shown(parent);
    let hidden = parent.children.len().saturating_sub(shown);
    let mut list = col()
        .w_full()
        .gap(space::SM)
        .pl(space::LG)
        .border_sides([0.0, 0.0, 0.0, size::BORDER], theme.border.hairline.into())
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
