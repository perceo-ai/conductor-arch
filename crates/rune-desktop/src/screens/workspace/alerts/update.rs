//! Readings of every chat, and what a finished edge sets off.
//!
//! A chat the app has opened is read by the chat timeline, so each frame
//! looks at what it holds. A chat the app has not opened is read here, once,
//! when the daemon says something ended in it: a turn finishing in a
//! workspace nobody is looking at is the case the sound exists for.

use archductor_core::archcar::protocol::ArchcarEvent;
use archductor_core::session_state::AgentSessionState;

use super::super::chat;
use super::state::State;
use super::{asks, duty, left_open, model, notify};
use crate::daemon::DaemonError;
use crate::domain::alerts::SoundGate;
use crate::domain::chat::SessionFacts;
use crate::domain::chat::busy::{Facts, Reading};
use crate::state::AppState;

/// How many rows a probe asks for. It wants the session, the subagent count
/// and the pending questions, not the conversation.
const PROBE_ROWS: usize = 1;

const fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.alerts
}

fn held(app: &AppState, thread_id: i64) -> bool {
    app.screens.workspace.chat.chat(thread_id).is_some()
}

/// The daemon announced something. Called for every event, after the chat
/// timeline has taken it in.
pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    notify::on_event(app, event);
    asks::on_event(app, event);
    left_open::on_event(app, event);
    match event {
        ArchcarEvent::SessionStarted {
            session_id,
            thread_id,
            workspace,
            kind,
            ready,
            runtime_state,
            ..
        } if !kind.is_shell() => {
            let alerts = state(app);
            alerts.sessions.insert(*session_id, *thread_id);
            alerts.places.insert(*thread_id, workspace.clone());
            // A session that just started is coming up. One the daemon is
            // only telling a new client about is working or parked, and
            // says which.
            let parked = if *ready {
                AgentSessionState::WaitingForInput
            } else {
                AgentSessionState::Starting
            };
            let facts = Facts {
                session: Some(SessionFacts {
                    id: *session_id,
                    runtime: runtime_state.unwrap_or(parked),
                    ready: *ready,
                }),
                ..Facts::default()
            };
            if facts.busy() {
                alerts.edges.note_busy(*thread_id);
            }
        }
        ArchcarEvent::SessionReady { thread_id, .. } => probe(app, *thread_id),
        ArchcarEvent::TurnCompleted { thread_id, .. } => {
            // A chat with no session has had its edge already, when the
            // session went.
            let live = app
                .screens
                .workspace
                .chat
                .chat(*thread_id)
                .is_none_or(|chat| chat.session.is_some());
            if live {
                state(app).edges.note_busy(*thread_id);
            }
            probe(app, *thread_id);
        }
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            let thread_id = interaction.thread_id;
            state(app)
                .places
                .insert(thread_id, interaction.workspace.clone());
            if !held(app, thread_id) {
                // Only a working agent asks, and nothing read this chat
                // while it worked.
                state(app).edges.note_busy(thread_id);
                probe(app, thread_id);
            }
        }
        ArchcarEvent::SessionExited { session_id, .. } => {
            let Some(thread_id) = state(app).sessions.remove(session_id) else {
                return;
            };
            // An opened chat is read on the next frame. For any other, a
            // session that is gone leaves nothing running.
            if !held(app, thread_id) && state(app).edges.observe(thread_id, false, Reading::Settled)
            {
                finished(app, thread_id);
            }
        }
        _ => {}
    }
}

/// Read a chat the app has not opened, to see whether it finished. A chat
/// the app has opened is left to the frame.
fn probe(app: &mut AppState, thread_id: i64) {
    if held(app, thread_id) {
        return;
    }
    if let Some(again) = state(app).probes.get_mut(&thread_id) {
        *again = true;
        return;
    }
    state(app).probes.insert(thread_id, false);
    app.daemon.clone().run(
        move |transport| chat::read(transport, thread_id, PROBE_ROWS),
        move |app, result| probed(app, thread_id, result),
    );
}

fn probed(app: &mut AppState, thread_id: i64, result: Result<chat::Pulled, DaemonError>) {
    let again = state(app).probes.remove(&thread_id).unwrap_or_default();
    if again {
        probe(app, thread_id);
    }
    let Ok(pulled) = result else {
        return;
    };
    if held(app, thread_id) {
        return;
    }
    let asking = pulled
        .interactions
        .as_ref()
        .is_some_and(|waiting| !waiting.is_empty());
    let facts = Facts {
        session: pulled.session,
        launching: false,
        blocked_on_user: asking,
        active_subagents: pulled.active_subagents,
    };
    // Something happened while this was being read: it may already be out
    // of date, and the read that follows decides.
    let reading = if again {
        Reading::Stale
    } else {
        Reading::Settled
    };
    if state(app)
        .edges
        .observe(thread_id, facts.busy(), reading)
    {
        finished(app, thread_id);
    }
}

/// The start of a frame: take a reading of every chat the app has opened,
/// and drop the mark from chats the person can now see. True when a mark
/// changed.
pub fn on_tick(app: &mut AppState) -> bool {
    let workspace = &mut app.screens.workspace;
    let mut done = Vec::new();
    for chat in workspace.chat.iter() {
        let reading = if chat.settled() {
            Reading::Settled
        } else {
            Reading::Stale
        };
        let busy = chat.busy_facts().busy();
        if workspace.alerts.edges.observe(chat.thread_id, busy, reading) {
            done.push(chat.thread_id);
        }
    }
    for thread_id in &done {
        finished(app, *thread_id);
    }
    let seen: Vec<i64> = if app.os.window_focused {
        let unseen = &app.screens.workspace.alerts.unseen;
        unseen
            .iter()
            .copied()
            .filter(|thread_id| model::on_screen(app, *thread_id))
            .collect()
    } else {
        Vec::new()
    };
    state(app).unseen.retain(|thread_id| !seen.contains(thread_id));
    !done.is_empty() || !seen.is_empty()
}

/// Chat `thread_id` just stopped working. Marked even when it is on screen:
/// the frame clears the mark the moment the person can see the chat.
fn finished(app: &mut AppState, thread_id: i64) {
    let unseen = &mut state(app).unseen;
    // One that finishes again keeps the place it has waited in.
    if !unseen.contains(&thread_id) {
        unseen.push(thread_id);
    }
    let placed = model::place(app, thread_id).map(|name| (name.to_owned(), thread_id));
    duty::spoken_for(app, placed.into_iter().collect(), move |app, quiet| {
        if quiet.is_empty() {
            ring(app, thread_id);
        }
    });
}

/// Play the sound for chat `thread_id`, unless the person turned it off or
/// would rather not hear it now.
fn ring(app: &AppState, thread_id: i64) {
    let gate = SoundGate {
        enabled: app.prefs.sounds.turn_finished,
        quiet_when_viewing: app.prefs.sounds.quiet_when_viewing,
        viewing: model::viewing(app, thread_id),
        // Asked now, not kept: it is the person's state at this moment
        // that matters.
        disturb: app.os.alerts.disturb(),
    };
    if gate.rings() {
        app.os.alerts.chime(&app.os.log);
    }
}
