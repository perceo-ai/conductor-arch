//! The find bar: the field, the count, the two steppers, and a line of the
//! text around the match on show.

use rune::{El, Tx, col};
use rune_kit::{FindBar, FindBarAppearance};

use super::super::keys;
use super::super::state::Chat;
use super::super::update::chats;
use super::update::{Msg, close, update};
use crate::state::AppState;
use crate::strings::find as copy;
use crate::theme::{Theme, radius, size, space, typography};
use crate::ui::{self, Ui};

/// The bar for `chat`, or `None` while it is closed.
#[must_use]
pub fn view(ui: &Ui, chat: &Chat) -> Option<El> {
    let find = &chat.find;
    if !find.open {
        return None;
    }
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let (current, total) = find.place();
    let typed = !find.query.text.trim().is_empty();
    let status = if typed {
        copy::count(current, total, find.is_searching())
    } else {
        String::new()
    };
    let bar = FindBar::new(&find.query)
        .appearance(FindBarAppearance::Inline)
        .label(copy::BAR)
        .input_label(copy::LABEL)
        .placeholder(copy::LABEL)
        .previous_label(copy::PREVIOUS)
        .next_label(copy::NEXT)
        .close_label(copy::CLOSE)
        .matches(current, total)
        .status_text(status)
        .input_key(keys::find_input(thread_id))
        .on_edit_opt(move |app: &mut AppState| {
            chats(app).chats.get_mut(&thread_id).map(|chat| &mut chat.find.query)
        })
        .on_change(move |app: &mut AppState, _: &mut Tx| {
            update(app, Msg::Typed { thread_id });
        })
        .on_step(move |app: &mut AppState, forward: bool, _: &mut Tx| {
            update(app, Msg::Step { thread_id, forward });
        })
        .on_close(move |app: &mut AppState, tx: &mut Tx| close(app, thread_id, tx))
        .build(&ui.kit)
        .key(keys::find(thread_id));
    let mut column = col().w_full().child(bar);
    let line = find.failed.clone().map(|reason| (reason, theme.status.error, "alert")).or_else(|| {
        find.snippet().map(|snippet| (snippet, theme.text.label, "note"))
    });
    if let Some((text, color, role)) = line {
        column = column.child(
            ui::label(&text, typography::SMALL, color)
                .truncate()
                .w_full()
                .px(space::PAGE)
                .py(space::XS)
                .role(role)
                .key(format!("chat-find-{thread_id}-snippet"))
                .border_sides([0.0, 0.0, size::BORDER, 0.0], theme.border.hairline.into()),
        );
    }
    Some(column)
}

/// Set the row of the match on show apart from its neighbours.
#[must_use]
pub fn mark(theme: &Theme, row: El) -> El {
    row.radius(radius::MD).fill(theme.accent.wash_soft.into())
}

/// Let a row take the keyboard: where focus goes when the bar closes, so
/// reading carries on from the match. A message is an article, which holds
/// no focus of its own, so while it has the keyboard it is a document.
///
/// Give this the outermost element of the row, the one the list keys:
/// focus is asked for by that key.
#[must_use]
pub fn landing(row: El) -> El {
    row.focusable(true).role("document")
}
