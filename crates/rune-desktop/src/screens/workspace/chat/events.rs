//! What the daemon announces, applied to the chats the app has opened.

use archductor_core::archcar::protocol::ArchcarEvent;
use archductor_core::session_state::AgentSessionState;

use super::state::{Load, Phase, State};
use super::update::chats;
use crate::domain::chat::{Plan, SessionFacts};
use crate::state::AppState;

/// The daemon announced something. Only chats the app has opened react.
pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    let state = chats(app);
    match event {
        ArchcarEvent::SessionMessagesUpdated { thread_id }
        | ArchcarEvent::ChatQueueUpdated { thread_id } => {
            if let Some(chat) = state.chats.get_mut(thread_id) {
                chat.find.rows_changed();
                chat.sync.request();
            }
        }
        ArchcarEvent::TurnCompleted { thread_id, .. }
        | ArchcarEvent::ChatStopChanged { thread_id } => flush(state, *thread_id),
        ArchcarEvent::ProviderInteractionRequested { interaction }
        | ArchcarEvent::ProviderInteractionResolved { interaction } => {
            flush(state, interaction.thread_id);
        }
        ArchcarEvent::SessionStarted {
            session_id,
            thread_id,
            kind,
            ready,
            runtime_state,
            replayed,
            ..
        } if !kind.is_shell() => {
            if let Some(chat) = state.chats.get_mut(thread_id) {
                let parked = if *ready {
                    AgentSessionState::WaitingForInput
                } else {
                    AgentSessionState::Starting
                };
                chat.session = Some(SessionFacts {
                    id: *session_id,
                    runtime: runtime_state.unwrap_or(parked),
                    ready: *ready,
                });
                // A replay is the daemon repeating itself after this app
                // reconnected, not the agent starting again.
                if !(*replayed && matches!(chat.phase, Phase::Failed(_) | Phase::Limited(_))) {
                    chat.phase = Phase::Ready;
                }
            }
        }
        ArchcarEvent::SessionReady {
            session_id,
            thread_id,
        } => {
            if let Some(chat) = state.chats.get_mut(thread_id) {
                chat.session = Some(SessionFacts {
                    id: *session_id,
                    runtime: AgentSessionState::WaitingForInput,
                    ready: true,
                });
                // An agent whose turn failed is ready again at once. What
                // went wrong stays said.
                if chat.phase == Phase::Launching {
                    chat.phase = Phase::Ready;
                }
                chat.sync.request();
            }
        }
        ArchcarEvent::SessionExited { session_id, .. } => {
            for chat in state.chats.values_mut() {
                if chat.session.is_some_and(|session| session.id == *session_id) {
                    chat.session = None;
                }
            }
        }
        ArchcarEvent::SessionError {
            thread_id: Some(thread_id),
            message,
            usage_limit,
            ..
        } => {
            if let Some(chat) = state.chats.get_mut(thread_id) {
                if *usage_limit {
                    chat.fail_at_limit(message.clone());
                } else {
                    chat.fail(message.clone());
                }
            }
        }
        ArchcarEvent::ChatPlanUpdated {
            thread_id,
            plan_mode,
            plan_path,
        } => {
            if let Some(chat) = state.chats.get_mut(thread_id) {
                chat.plan = Plan {
                    planning: *plan_mode,
                    path: plan_path.clone(),
                };
            }
        }
        _ => {}
    }
}

fn flush(state: &mut State, thread_id: i64) {
    if let Some(chat) = state.chats.get_mut(&thread_id) {
        chat.find.rows_changed();
        chat.sync.flush();
    }
}

/// Events may have been missed: read every chat that is holding rows.
pub fn on_resync(app: &mut AppState) {
    for chat in chats(app).chats.values_mut() {
        if chat.load != Load::Pending {
            chat.sync.flush();
        }
    }
}
