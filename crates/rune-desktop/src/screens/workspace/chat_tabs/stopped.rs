//! Which chats stopped and wait for a person, for the marks on their tabs.
//!
//! The daemon keeps this for every chat, so a chat that failed is marked
//! whether or not it was opened, and again after the app restarts.

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::turn_stop::{ChatStop, TurnStopCause};

use crate::domain::ChatId;
use crate::expect_response;
use crate::state::{AppState, Resource};

#[derive(Debug, Default)]
pub struct State {
    chats: Resource<BTreeMap<ChatId, TurnStopCause>>,
}

/// Why `chat` stopped, while nothing but a person will make it go on.
#[must_use]
pub fn cause(app: &AppState, chat: ChatId) -> Option<TurnStopCause> {
    let state = &app.screens.workspace.chat_tabs.stopped;
    state.chats.value()?.get(&chat).copied()
}

fn stopped(stops: Vec<ChatStop>) -> BTreeMap<ChatId, TurnStopCause> {
    let waits = |stop: &ChatStop| stop.cleared_at.is_none() && !stop.continuing;
    let stops = stops.into_iter().filter(waits);
    stops.map(|stop| (ChatId(stop.thread_id), stop.cause)).collect()
}

pub fn read(app: &mut AppState) {
    if !app.screens.workspace.chat_tabs.stopped.chats.begin() {
        return;
    }
    let request = ArchcarRequest::ListChatStops { include_past: false };
    app.daemon.request(request, |app, response| {
        let answer = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatStops { stops } => stopped(stops))
        });
        // Something changed while this was on its way.
        if app.screens.workspace.chat_tabs.stopped.chats.finish(answer) {
            read(app);
        }
    });
}
