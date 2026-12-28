//! Questions an Archductor left behind.
//!
//! A question in a chat a running Archductor watches is not announced: the
//! person is to hear of it from the Archductor. If the Archductor then goes
//! down, nobody passes it on. So a while after one may have gone down, the
//! questions still open in the chats it watches are announced, each once.

use std::collections::HashSet;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use rune::Tx;

use super::notify;
use crate::expect_response;
use crate::state::AppState;

/// How long an Archductor has to come back, in seconds. Longer than an agent
/// takes to start again, so a restart announces nothing.
pub(super) const GRACE: f64 = 30.0;

/// The wake-up this timer owns.
const WAKE: rune::WakeKey = rune::WakeKey::new(0x5750_3139);

#[derive(Debug, Default)]
pub(super) struct LeftOpen {
    /// Questions the person was told of, or had on screen.
    told: HashSet<String>,
    look: Look,
}

/// When to look for questions left open.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Look {
    #[default]
    No,
    /// Something happened; the next frame knows what time it is.
    Wanted,
    /// At this time, in seconds on the app's clock.
    At(f64),
}

const fn left_open(app: &mut AppState) -> &mut LeftOpen {
    &mut app.screens.workspace.alerts.left_open
}

/// Question `id` was announced, or was on screen when it was asked.
pub(super) fn told(app: &mut AppState, id: &str) {
    left_open(app).told.insert(id.to_owned());
}

/// Question `id` was left to an Archductor after all.
pub(super) fn left_to_archductor(app: &mut AppState, id: &str) {
    left_open(app).told.remove(id);
}

pub(super) fn on_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::ProviderInteractionResolved { interaction } => {
            left_open(app).told.remove(&interaction.id);
        }
        ArchcarEvent::SessionExited { session_id, .. } => {
            let sessions = &app.screens.workspace.alerts.sessions;
            // A session the app never heard start could be anyone's.
            let whose = sessions.get(session_id).copied();
            if whose.is_none_or(|chat| is_archductor(app, chat)) {
                look_soon(app);
            }
        }
        // A turn that ended may have ended badly.
        ArchcarEvent::TurnCompleted { thread_id, .. }
        | ArchcarEvent::SessionError {
            thread_id: Some(thread_id),
            ..
        } if is_archductor(app, *thread_id) => look_soon(app),
        _ => {}
    }
}

/// Announcements were missed, one of an Archductor going down perhaps.
pub fn on_resync(app: &mut AppState) {
    look_soon(app);
}

fn is_archductor(app: &AppState, chat: i64) -> bool {
    app.inventory.archductors().iter().any(|one| one.thread_id == chat)
}

/// Look after the grace period. One look already planned is kept: a busy
/// Archductor must not put it off for ever.
fn look_soon(app: &mut AppState) {
    let look = &mut left_open(app).look;
    if *look == Look::No {
        *look = Look::Wanted;
    }
}

/// The start of a frame: plan the look, or take it when it is due.
pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) {
    let look = &mut left_open(app).look;
    let due = match *look {
        Look::No => return,
        Look::Wanted => now + GRACE,
        Look::At(due) => due,
    };
    if due > now {
        *look = Look::At(due);
        tx.wake_at_key(WAKE, due);
        return;
    }
    *look = Look::No;
    announce(app);
}

fn announce(app: &mut AppState) {
    // Read now and not remembered: a restart of the service closes the
    // questions its agents had open, and one may just have been answered.
    let request = ArchcarRequest::ListProviderInteractions {
        thread_id: None,
        pending_only: true,
    };
    app.daemon.clone().request(request, |app, response| {
        let open = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ProviderInteractions { interactions } => interactions)
        });
        for interaction in open.unwrap_or_default() {
            let told = left_open(app).told.contains(&interaction.id);
            let watched = app
                .inventory
                .watched(&interaction.workspace, interaction.thread_id);
            if watched && !told {
                // As if it were asked now. It stays quiet when its
                // Archductor is up, or another one is.
                notify::on_event(app, &ArchcarEvent::ProviderInteractionRequested { interaction });
            }
        }
    });
}
