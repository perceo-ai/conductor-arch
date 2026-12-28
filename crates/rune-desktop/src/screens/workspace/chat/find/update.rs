//! When a search runs and where it takes the reader. The only writer of
//! [`State`](super::State).

use std::sync::Arc;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{LiveRegion, Tx};

use super::super::keys;
use super::super::state::Chat;
use super::super::update::chats;
use super::state::{Bring, State};
use crate::daemon::{DaemonError, Transport};
use crate::domain::chat::ask;
use crate::domain::chat::search::{self, Index, Match};
use crate::domain::chat::tunables::{FIND_DEBOUNCE, FIND_MARGIN, WINDOW_STEP};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::find as copy;

/// What one search brings back.
#[derive(Debug, Clone)]
pub struct Found {
    index: Arc<Index>,
    query: String,
    matches: Vec<Match>,
}

/// Something that happened to the find bar of chat `thread_id`.
#[derive(Debug, Clone)]
pub enum Msg {
    /// The query was edited.
    Typed { thread_id: i64 },
    /// Go to the next match, or the one before.
    Step { thread_id: i64, forward: bool },
    /// A search came back.
    Searched {
        thread_id: i64,
        result: Box<Result<Found, DaemonError>>,
    },
    Close { thread_id: i64 },
}

/// Apply `msg`.
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Typed { thread_id } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.find.typing.set(FIND_DEBOUNCE);
            }
        }
        Msg::Step { thread_id, forward } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                let (current, total) = chat.find.place();
                if let Some(next) = search::step(current, total, forward) {
                    go_to(chat, next);
                }
            }
        }
        Msg::Searched { thread_id, result } => searched(app, thread_id, *result),
        Msg::Close { thread_id } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.find = State {
                    landed: chat.find.current_row.take(),
                    ..State::default()
                };
                chat.cards.keep_revealed();
            }
        }
    }
}

/// Open the find bar of chat `thread_id` and put the caret in it. Opening
/// it again selects what is there, so typing replaces it.
pub fn open(app: &mut AppState, thread_id: i64, tx: &mut Tx) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    chat.find.open = true;
    chat.find.landed = None;
    let end = chat.find.query.text.len();
    chat.find.query.anchor = 0;
    chat.find.query.focus = end;
    tx.focus(keys::find(thread_id), false);
}

/// Close the bar. The keyboard goes to the match the reader was on, so
/// reading carries on from there.
pub fn close(app: &mut AppState, thread_id: i64, tx: &mut Tx) {
    let row = chats(app)
        .chats
        .get(&thread_id)
        .and_then(|chat| chat.find.current_row.clone());
    update(app, Msg::Close { thread_id });
    if let Some(row) = row {
        tx.focus(keys::row(&row), true);
    }
}

/// Open the cards that hide match `found`, and close those opened for the
/// match before.
fn reveal(chat: &mut Chat, index: &Index, found: Match) {
    let path = index.path(found);
    // The card of the row that matched opens only when its line does not
    // already say it.
    let hidden = if index.in_body(found, &chat.find.searched) {
        path
    } else {
        path.split_last().map_or(path, |(_, above)| above)
    };
    // The row itself is named even so: it may be further back than an open
    // card shows.
    chat.cards.reveal(hidden, path);
    chat.find.current_path = path.to_vec();
}

/// Scroll to the match on show, whose row is held.
fn land(chat: &mut Chat, key: String) {
    chat.find.awaiting_row = None;
    chat.scroll.jump_to(key);
    let nested = chat.find.current_path.get(1..).and_then(<[String]>::last);
    chat.find.bring = nested.map(|row| Bring {
        row: keys::row(row),
        drawn: false,
    });
}

/// Make match `at` the one on show and bring its row into view. A row
/// older than the rows held is asked for first.
fn go_to(chat: &mut Chat, at: usize) {
    let find = &mut chat.find;
    let Some(index) = find.index.clone() else {
        return;
    };
    let Some(found) = find.matches.get(at).copied() else {
        return;
    };
    let Some(row) = index.row_id(found).map(str::to_owned) else {
        return;
    };
    find.current = Some(at);
    find.current_row = Some(row.clone());
    find.announce = true;
    find.bring = None;
    reveal(chat, &index, found);
    let key = keys::row(&row);
    if chat.has_row_key(&key) {
        land(chat, key);
        return;
    }
    chat.find.awaiting_row = Some(row);
    let needed = index.rows_needed(found) + FIND_MARGIN;
    if chat.limit < needed {
        chat.limit = needed;
    }
    chat.sync.flush();
}

/// A read of the chat landed. If a match was waiting for its row, go to
/// it, or ask for more: the chat may have grown since it was indexed.
pub fn read(chat: &mut Chat) {
    let Some(row) = chat.find.awaiting_row.clone() else {
        return;
    };
    let key = keys::row(&row);
    if chat.has_row_key(&key) {
        land(chat, key);
    } else if chat.withheld > 0 {
        chat.limit += WINDOW_STEP;
        chat.sync.flush();
    } else {
        // Every row is held and this one is not among them: it is gone.
        chat.find.awaiting_row = None;
    }
}

fn searched(app: &mut AppState, thread_id: i64, result: Result<Found, DaemonError>) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    let reading = chat.row(chat.top_row).map(|row| row.id.clone());
    let at_end = chat.scroll.follow() == super::super::scroll::Follow::End;
    let find = &mut chat.find;
    find.searching = false;
    if !find.open {
        return;
    }
    let found = match result {
        Ok(found) => found,
        // An answer from the machine the app has left: nothing happened.
        Err(DaemonError::Superseded) => return,
        Err(error) => {
            find.failed = Some(copy::failed(&error.to_string()));
            return;
        }
    };
    find.failed = None;
    find.stale = false;
    let held_row = find.current_row.take();
    let held = std::mem::take(&mut find.current_path);
    let place = found
        .index
        .position_of(&found.matches, &held)
        .or_else(|| {
            let reading = reading.as_deref().filter(|_| !at_end);
            found.index.nearest(&found.matches, reading)
        });
    let on = place.and_then(|at| found.matches.get(at)).copied();
    let moved = on.is_none_or(|on| found.index.path(on) != held);
    let retyped = find.searched != found.query;
    let index = Arc::clone(&found.index);
    find.index = Some(found.index);
    find.matches = found.matches;
    find.searched = found.query;
    find.current = None;
    match place {
        // The reader is already on this match: leave the view where it is.
        // What was typed since can be in a part of it that is still hidden.
        // With nothing typed the chat has only grown, and a card the reader
        // closed meanwhile stays closed.
        Some(at) if !moved => {
            find.current = Some(at);
            find.current_row = held_row;
            if let Some(on) = on.filter(|_| retyped) {
                reveal(chat, &index, on);
            }
        }
        Some(at) => go_to(chat, at),
        None => {
            find.awaiting_row = None;
            find.announce = true;
            chat.cards.reveal(&[], &[]);
        }
    }
}

/// Read the whole chat and index it. Off the UI thread.
fn index(transport: &dyn Transport, thread_id: i64, plan: Option<&str>) -> Result<Index, DaemonError> {
    let items = expect_response!(
        transport.send(ArchcarRequest::GetChatProjection {
            thread_id,
            limit: None,
        })?,
        ArchcarResponse::ChatProjection { items, .. } => items
    )?;
    Ok(Index::build(items, plan))
}

/// Start the search the bar is owed, if one is not already running.
fn start(app: &mut AppState, thread_id: i64) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    let query = chat.find.query.text.trim().to_owned();
    if query.is_empty() {
        let find = &mut chat.find;
        find.matches.clear();
        find.searched.clear();
        find.current = None;
        find.current_row = None;
        find.current_path.clear();
        find.bring = None;
        find.awaiting_row = None;
        find.failed = None;
        chat.cards.reveal(&[], &[]);
        return;
    }
    if chat.find.searching {
        // One at a time. The one in flight is for an older query or an
        // older chat; ask again once it lands.
        chat.find.typing.set_once(FIND_DEBOUNCE);
        return;
    }
    chat.find.searching = true;
    let held = chat.find.index.clone().filter(|_| !chat.find.stale);
    let plan = ask::plan(&chat.interactions).map(|record| record.detail.clone());
    app.daemon.clone().run(
        move |transport| {
            let index = match held {
                Some(index) => index,
                None => Arc::new(index(transport, thread_id, plan.as_deref())?),
            };
            let matches = index.search(&query);
            Ok(Found {
                index,
                query,
                matches,
            })
        },
        move |app, result| {
            let result = Box::new(result);
            update(app, Msg::Searched { thread_id, result });
        },
    );
}

/// Once per frame: run the searches that are due, and say a new match
/// aloud. True when something a view reads changed.
pub fn on_tick(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let mut due = Vec::new();
    let mut changed = false;
    for chat in chats(app).chats.values_mut() {
        let find = &mut chat.find;
        if !find.open {
            continue;
        }
        // One frame after the jump to the row that holds it: by then its
        // card is drawn open, and the two scrolls do not compete.
        match &mut find.bring {
            Some(bring) if bring.drawn => {
                tx.scroll_into_view(bring.row.clone());
                find.bring = None;
            }
            Some(bring) => {
                bring.drawn = true;
                tx.wake_at(clock);
                changed = true;
            }
            None => {}
        }
        let typed = find.typing.poll(clock, tx);
        let rescan = find.rescan.poll(clock, tx) && find.stale;
        if typed || rescan {
            due.push(chat.thread_id);
        }
        if std::mem::take(&mut find.announce) {
            let (current, total) = find.place();
            let said = match current {
                Some(current) => {
                    copy::announce(current, total, &find.snippet().unwrap_or_default())
                }
                None => copy::count(None, total, find.is_searching()),
            };
            tx.announce(said, LiveRegion::Polite);
            changed = true;
        }
    }
    for thread_id in due {
        start(app, thread_id);
        changed = true;
    }
    changed
}
