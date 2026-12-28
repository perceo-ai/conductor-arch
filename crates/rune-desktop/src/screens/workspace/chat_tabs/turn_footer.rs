//! The line under the answer that ends a finished turn: how long the turn
//! took, then a menu that copies the answer or forks the chat there.
//!
//! Under the newest one it always shows. Under an older one it shows while
//! the pointer is on the answer or the keyboard is in the line. Its room is
//! there either way, so nothing moves, and a screen reader always finds it.
//!
//! Pointing at the time says when the turn ran and on which model. The menu
//! says it too, for whoever has no pointer.
//!
//! An Archductor is one chat and has no second one, so its menu only copies.

use std::rc::Rc;

use archductor_core::provider_projection::format_provider_turn_duration;
use rune::{El, col, row};
use rune_kit::Kit;

use super::super::chat::Chat;
use super::fork::{can_fork, fork};
use crate::domain::{ChatId, models};
use crate::domain::chat::timeline::ends_turn;
use crate::domain::chat::row::LocalMoment;
use crate::domain::chat::{Generation, Row};
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::strings::time;
use crate::theme::{Theme, space, typography};
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::toast::Toast;
use crate::ui::{self, Ui, icons, label, overlay};

/// The key of the menu under row `row_id` of chat `thread_id`. Its items
/// are `<key>-copy`, `<key>-fork-chat` and `<key>-fork-workspace`.
#[must_use]
pub fn menu_key(thread_id: i64, row_id: &str) -> String {
    format!("turn-{thread_id}-{}", row_id.replace('/', "_"))
}

/// Row `index` of `chat`, when the line goes under it. It stays while its
/// menu is open, even if the agent starts again meanwhile.
fn ending<'a>(app: &AppState, chat: &'a Chat, index: usize) -> Option<&'a Row> {
    // A message on its way means the newest turn is not over.
    let idle = chat.generation() == Generation::Idle && chat.pending.is_empty();
    let row = chat.rows.get(index)?;
    let ends = ends_turn(&chat.rows, index, idle, chat.leading_user_turn)
        || app.overlays.is_open(&menu_key(chat.thread_id, &row.id));
    ends.then_some(row)
}

/// Whether no turn of `chat` that ended has a line below row `index`.
fn is_newest(app: &AppState, chat: &Chat, index: usize) -> bool {
    !(index + 1..chat.rows.len()).rev().any(|later| ending(app, chat, later).is_some())
}

/// `drawn` is row `index` of `chat`. When that row ends a finished turn,
/// the line goes under it. [`menus`] draws the menu it opens.
#[must_use]
pub fn attach(
    app: &AppState,
    theme: &Theme,
    kit: &Rc<Kit>,
    chat: &Chat,
    index: usize,
    drawn: El,
) -> El {
    let Some(this) = ending(app, chat, index) else {
        return drawn;
    };
    let button = ui::icon_button(&icons::ELLIPSIS, copy::MESSAGE_ACTIONS).build(kit);
    let key = menu_key(chat.thread_id, &this.id);
    let took = this.took_ms.map(|took| {
        let took = format_provider_turn_duration(took);
        let shown = label(&took, typography::CAPTION, theme.text.faint).key(took_key(&key));
        match details(this) {
            Some(details) => shown
                .label(copy::took_with(&took, &details))
                .help(details),
            None => shown.label(copy::took(&took)),
        }
    });
    let line = row()
        .items_center()
        .gap(space::XS)
        .pt(space::XS)
        .children(took)
        .child(Menu::trigger(&key, app, kit, button));
    // The pointer is on the menu, not on the answer, while that is open.
    if app.overlays.is_open(&key) || is_newest(app, chat, index) {
        return col().w_full().child(drawn).child(line);
    }
    col().w_full().hover_group().child(drawn).child(line.group_opacity(0.0, 1.0))
}

/// The key of the time beside the menu `menu_key`.
#[must_use]
pub fn took_key(menu_key: &str) -> String {
    format!("{menu_key}-took")
}

/// When the turn that `row` ends ran, and on which model.
fn details(row: &Row) -> Option<String> {
    let worked = row.worked.as_ref()?;
    let moment = |moment: LocalMoment| (moment.at, moment.utc_offset);
    let period = time::period(moment(worked.started), moment(worked.ended), ui::now());
    let model = worked.model.as_deref().map(models::name);
    Some(copy::turn_details(&period, model.as_deref()))
}

/// Draw the open menu of one of `chat`'s turns, if one is open. The rows
/// are built inside the list, which cannot reach the overlay layer.
pub fn menus(app: &AppState, ui: &mut Ui, chat: &Chat) {
    if app.overlays.stack.is_empty() {
        return;
    }
    let open = chat
        .rows
        .iter()
        .find(|row| app.overlays.is_open(&menu_key(chat.thread_id, &row.id)));
    let Some(row) = open else {
        return;
    };
    let thread = ChatId(chat.thread_id);
    let answer = row.body.clone();
    let heading = details(row).map(Entry::Heading);
    let menu = Menu::new(&menu_key(chat.thread_id, &row.id), copy::MESSAGE_ACTIONS);
    let menu = menu.entries(heading).entry(
        Item::new("copy", copy::COPY_MESSAGE, |app| {
            overlay::toast(app, Toast::success(copy::MESSAGE_COPIED));
        })
        .copies(answer)
        .icon(&icons::COPY),
    );
    let menu = match row.timeline_seq {
        Some(through) if can_fork(app, thread) => menu
            .entry(
                Item::new("fork-chat", copy::FORK_CHAT, move |app| {
                    fork(app, thread, through, false);
                })
                .icon(&icons::PLUS),
            )
            .entry(
                Item::new("fork-workspace", copy::FORK_WORKSPACE, move |app| {
                    fork(app, thread, through, true);
                })
                .icon(&icons::GIT_BRANCH),
            ),
        _ => menu,
    };
    menu.overlay(app, ui);
}
