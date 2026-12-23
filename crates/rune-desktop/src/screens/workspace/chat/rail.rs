//! The message rail: one tick per message the reader sent, down the right
//! edge. Press a tick to jump to its message; with the rail focused the
//! four arrow keys, Home and End move between messages.

use rune::{El, Key, KeyEvent, Tx, col, el, row};

use super::keys;
use super::state::Chat;
use super::update::{MarkStep, Msg, update};
use crate::domain::chat::rail::{self, Tick};
use crate::domain::chat::tunables::RAIL_MIN_MESSAGES;
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::theme::{Theme, radius, size};

/// The rail, or `None` for a chat too short to need an index.
#[must_use]
pub fn view(theme: &Theme, chat: &Chat) -> Option<El> {
    if chat.marks.len() < RAIL_MIN_MESSAGES {
        return None;
    }
    let thread_id = chat.thread_id;
    let ticks = rail::ticks(chat.marks.len(), chat.viewport_height, size::RAIL_PITCH);
    let active = rail::active_mark(&chat.marks, chat.top_row)
        .and_then(|mark| rail::tick_of(&ticks, mark));
    let mut stack = col()
        .key(keys::rail(thread_id))
        .w(size::RAIL)
        .h_full()
        .justify_center()
        .role("navigation")
        .label(copy::RAIL_LABEL)
        .description(copy::RAIL_HELP)
        .focusable(true)
        .focus_ring(size::FOCUS_RING, 0.0, theme.accent.fill.into())
        .radius(radius::XS)
        .on_key(move |app: &mut AppState, event: &KeyEvent, _: &mut Tx| {
            let step = match event.key {
                Key::Up | Key::Left => MarkStep::Previous,
                Key::Down | Key::Right => MarkStep::Next,
                Key::Home => MarkStep::First,
                Key::End => MarkStep::Last,
                _ => return false,
            };
            update(app, Msg::StepMark { thread_id, step });
            true
        });
    for (index, tick) in ticks.iter().enumerate() {
        stack = stack.child(self::tick(theme, chat, *tick, active == Some(index)));
    }
    Some(stack)
}

/// One tick: a short bar in a slot as tall as the pitch, so the whole slot
/// is the target, not just the bar.
fn tick(theme: &Theme, chat: &Chat, tick: Tick, active: bool) -> El {
    let thread_id = chat.thread_id;
    let mark = tick.mark;
    let preview = chat.marks.get(mark).map_or("", |mark| mark.preview.as_str());
    let label = copy::rail_tick(mark, chat.marks.len(), preview, tick.count);
    let ((length, thickness), color) = if active {
        (size::RAIL_TICK_ACTIVE, theme.text.heading)
    } else {
        (size::RAIL_TICK, theme.text.faint)
    };
    let bar = el()
        .w(length)
        .h(thickness)
        .radius(radius::PILL)
        .fill(color.into());
    row()
        .key(keys::rail_tick(thread_id, mark))
        .w_full()
        .h(size::RAIL_PITCH)
        .items_center()
        .justify_end()
        .role("button")
        .label(label.clone())
        .help(label)
        .a11y_selected(active)
        .tab_index(-1)
        .on_press(move |app: &mut AppState| update(app, Msg::JumpToMark { thread_id, mark }))
        .child(bar)
}
