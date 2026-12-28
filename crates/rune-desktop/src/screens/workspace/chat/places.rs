//! Keeping where each chat was being read over a restart of the app.
//!
//! The place itself is the chat's own ([`Scroll::saved`]). It is copied into
//! the preferences whenever they are saved, quitting included, and read back
//! the first time a chat comes on screen.
//!
//! [`Scroll::saved`]: super::scroll::Scroll::saved

use super::scroll::{Anchor, Position};
use super::state::Home;
use super::update::chats;
use crate::daemon::DaemonId;
use crate::domain::ChatId;
use crate::screens::workspace::composer;
use crate::settings::Place;
use crate::state::AppState;

/// Chat `thread_id` is coming on screen: the first time, take up the place
/// it was left at.
pub(super) fn restore(app: &mut AppState, thread_id: i64) {
    let before = chats(app).show(thread_id).home;
    if matches!(before, Home::In(_)) {
        return;
    }
    chats(app).show(thread_id).home = Home::Unknown;
    let Some(target) = composer::target(app, thread_id) else {
        return;
    };
    let workspace = target.workspace_id;
    let view = app.prefs.view(&app.daemon.identity());
    let place = view.places.get(&ChatId(thread_id));
    let anchor = place.filter(|place| place.workspace == workspace).map(|place| Anchor {
        row: place.row.clone(),
        offset: f64::from(place.offset),
    });
    let chat = chats(app).show(thread_id);
    chat.home = Home::In(workspace);
    // Where it was not known the first time, the reader has moved since.
    if let Some(anchor) = anchor.filter(|_| before == Home::Unseen) {
        chat.scroll.left_at(anchor);
    }
}

/// Copy the place of every chat opened on `daemon` into the preferences. One
/// that is at its end has none: that is where a chat opens anyway.
pub fn keep_places(app: &mut AppState, daemon: &DaemonId) {
    let mut places = Vec::new();
    for chat in app.screens.workspace.chat.iter() {
        let Home::In(workspace) = chat.home else {
            continue;
        };
        let place = match chat.scroll.saved() {
            Position::End => None,
            Position::At(anchor) => Some(Place {
                workspace,
                row: anchor.row.clone(),
                offset: whole_points(anchor.offset),
            }),
        };
        places.push((ChatId(chat.thread_id), place));
    }
    for (chat, place) in places {
        match place {
            Some(place) => {
                app.prefs.view_mut(daemon).places.insert(chat, place);
            }
            // Asked first, so that a daemon nothing is remembered about
            // stays that way.
            None if app.prefs.view(daemon).places.contains_key(&chat) => {
                app.prefs.view_mut(daemon).places.remove(&chat);
            }
            None => {}
        }
    }
}

/// Another daemon answers now, whose chats only share their numbers with the
/// open ones: do not remember those as its own.
pub fn forget_places(app: &mut AppState) {
    for chat in chats(app).chats.values_mut() {
        chat.home = Home::Unseen;
    }
}

#[allow(clippy::cast_possible_truncation)]
fn whole_points(offset: f64) -> i32 {
    offset.round() as i32
}
