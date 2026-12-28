//! Work that needs a frame: carrying out scroll moves, starting the reads
//! that are due, and answering the scroll viewport.

use std::ops::Range;

use rune::{ScrollAnchor, ScrollPos, ScrollSource, Tx};

use super::cards;
use super::keys;
use super::pull;
use super::scroll::{Anchor, Cause, Move, Report};
use super::state::Chat;
use super::sync::Step;
use super::update::{Msg, chats, update};
use crate::domain::chat::tunables::{IMAGE_POLL, SLOW_START};
use crate::domain::chat::{Generation, rail};
use crate::state::AppState;
use crate::ui;

/// Once per frame: carry out scroll moves, start the reads that are due,
/// and notice a slow start. True when something the view reads changed.
pub fn on_tick(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = super::find::on_tick(app, clock, tx);
    let mut due = Vec::new();
    let on_screen = chats(app).on_screen.clone();
    for thread_id in on_screen.iter().copied() {
        // A picture that finished decoding has to be drawn, and one still
        // decoding looked at again.
        if cards::on_tick(app, thread_id) {
            tx.wake_at(clock + IMAGE_POLL);
            changed = true;
        }
    }
    for chat in chats(app).chats.values_mut() {
        let shown = on_screen.contains(&chat.thread_id);
        changed |= super::prompts::on_tick(chat, shown, clock, tx);
        for step in chat.scroll.take_moves() {
            perform(tx, chat.thread_id, step);
        }
        match chat.sync.poll(clock) {
            Step::Read => due.push((chat.thread_id, chat.limit)),
            Step::WakeAt(time) => tx.wake_at(time),
            Step::Wait => {}
        }
        changed |= watch_start(chat, clock, tx);
        changed |= watch_limit(chat, clock, tx);
    }
    for (thread_id, limit) in due {
        app.daemon.clone().run(
            move |transport| pull::read(transport, thread_id, limit),
            move |app, result| {
                let result = Box::new(result);
                update(app, Msg::Pulled { thread_id, result });
            },
        );
    }
    changed
}

/// Track how long the agent has been coming up, so a slow start says so
/// instead of looking like a hang.
fn watch_start(chat: &mut Chat, clock: f64, tx: &mut Tx) -> bool {
    let state = chat.generation();
    let slow = if state == Generation::Idle {
        chat.busy_since = None;
        false
    } else {
        let since = *chat.busy_since.get_or_insert(clock);
        let slow = state == Generation::Starting && clock - since >= SLOW_START;
        if state == Generation::Starting && !slow {
            tx.wake_at(since + SLOW_START);
        }
        slow
    };
    let changed = slow != chat.slow_start;
    chat.slow_start = slow;
    changed
}

/// Draw again when a usage limit resets, so the card stops saying that it
/// will.
fn watch_limit(chat: &mut Chat, clock: f64, tx: &mut Tx) -> bool {
    let resets_at = chat.usage_limit.as_ref().and_then(|limit| limit.stop.resets_at);
    let left = resets_at.map(|at| at - ui::now());
    let over = resets_at.filter(|_| left.is_some_and(|left| left <= 0));
    if let Some(left) = left.and_then(|left| i32::try_from(left).ok()).filter(|_| over.is_none()) {
        tx.wake_at(clock + f64::from(left));
    }
    let changed = over != chat.limit_over;
    chat.limit_over = over;
    changed
}

fn perform(tx: &mut Tx, thread_id: i64, step: Move) {
    match step {
        Move::ToEnd => tx.scroll_to_bottom_instant(keys::scroll(thread_id)),
        Move::SettleAtEnd => tx.scroll_to_bottom(keys::scroll(thread_id)),
        Move::ToAnchor(anchor) => tx.scroll_to_anchor(ScrollAnchor::from_viewport_offset(
            anchor.row,
            anchor.offset,
        )),
    }
}

/// The chat's scroll viewport moved, resized, or just appeared.
pub fn scrolled(app: &mut AppState, thread_id: i64, position: ScrollPos, tx: &mut Tx) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        tx.live_only();
        return;
    };
    let [_, offset] = position.offset;
    let [_, max] = position.max;
    let [_, height] = position.viewport;
    let report = Report {
        offset: f64::from(offset),
        max: f64::from(max),
        cause: match position.source {
            ScrollSource::Direct | ScrollSource::Momentum => Cause::Reader,
            _ => Cause::Layout,
        },
    };
    let offered = chat.scroll.offers_end();
    let mut scroll = std::mem::take(&mut chat.scroll);
    let (moves, read_anchor) = scroll.report(report, |key| chat.has_row_key(key));
    chat.scroll = scroll;
    for step in moves {
        perform(tx, thread_id, step);
    }
    if read_anchor {
        tx.read_anchor(
            keys::rows(thread_id),
            move |app: &mut AppState, anchor: Option<(String, f32)>, tx: &mut Tx| {
                if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                    chat.scroll.anchored(anchor.map(|(row, offset)| Anchor {
                        row,
                        offset: f64::from(offset),
                    }));
                }
                tx.live_only();
            },
        );
    }
    // The rail reads the height from here, and the button that goes to the
    // end whether to show. Nothing else drawn does.
    let resized = (chat.viewport_height - height).abs() > f32::EPSILON;
    chat.viewport_height = height;
    if !resized && offered == chat.scroll.offers_end() {
        tx.live_only();
    }
}

/// The rows on screen changed. True when the rail's active tick moved.
pub fn visible_rows(app: &mut AppState, thread_id: i64, rows: &Range<usize>) -> bool {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return false;
    };
    let before = rail::active_mark(&chat.marks, chat.top_row);
    chat.top_row = rows.start;
    chat.cards.set_visible(rows);
    before != rail::active_mark(&chat.marks, chat.top_row)
}

/// "Show earlier messages" was pressed: note the row at the top of the
/// view, then ask for more.
pub fn show_earlier(thread_id: i64, tx: &mut Tx) {
    tx.read_anchor(
        keys::rows(thread_id),
        move |app: &mut AppState, anchor: Option<(String, f32)>, _: &mut Tx| {
            let anchor = anchor.map(|(row, offset)| Anchor {
                row,
                offset: f64::from(offset),
            });
            update(app, Msg::ShowEarlier { thread_id, anchor });
        },
    );
}
