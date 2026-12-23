//! Whether a chat's agent is producing output, and why not if not.
//!
//! One function answers it for the loader, the composer and the tab strip,
//! so they cannot disagree. The distinction that matters is between "no
//! output is coming" and "output is coming but has not started": a session
//! still launching looks idle in the raw fields, and calling it idle is
//! what makes a slow start feel like a hang.

use archductor_core::session_state::AgentSessionState;

/// What the agent is doing, as far as a reader is concerned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Generation {
    /// Nothing is coming until someone sends something.
    #[default]
    Idle,
    /// Output is coming; the agent is not up yet.
    Starting,
    Generating,
}

/// The live agent session behind a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionFacts {
    pub id: i64,
    pub runtime: AgentSessionState,
    /// Parked and waiting for input.
    pub ready: bool,
}

/// `launching`: a message was sent and no session has been announced yet.
/// `blocked_on_user`: the agent asked something and waits for the answer.
#[must_use]
pub const fn generation(
    session: Option<&SessionFacts>,
    launching: bool,
    blocked_on_user: bool,
) -> Generation {
    // A blocked agent reports a turn in flight, but only the person can end
    // the wait. A loader there is how a blocked agent sits unnoticed.
    if blocked_on_user {
        return Generation::Idle;
    }
    let Some(session) = session else {
        return if launching {
            Generation::Starting
        } else {
            Generation::Idle
        };
    };
    if session.ready {
        return Generation::Idle;
    }
    match session.runtime {
        AgentSessionState::Running
        | AgentSessionState::Streaming
        | AgentSessionState::ToolRunning => Generation::Generating,
        AgentSessionState::Starting => Generation::Starting,
        AgentSessionState::WaitingForInput
        | AgentSessionState::Interrupted
        | AgentSessionState::Failed
        | AgentSessionState::Exited
        | AgentSessionState::Archived => Generation::Idle,
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::session_state::AgentSessionState;

    use super::{Generation, SessionFacts, generation};

    const fn session(runtime: AgentSessionState, ready: bool) -> SessionFacts {
        SessionFacts {
            id: 1,
            runtime,
            ready,
        }
    }

    #[test]
    fn no_session_is_idle_unless_one_is_launching() {
        assert_eq!(generation(None, false, false), Generation::Idle);
        assert_eq!(generation(None, true, false), Generation::Starting);
    }

    #[test]
    fn a_ready_session_is_idle_whatever_its_runtime_state() {
        let parked = session(AgentSessionState::Running, true);
        assert_eq!(generation(Some(&parked), false, false), Generation::Idle);
    }

    #[test]
    fn working_states_generate_and_parked_states_do_not() {
        for runtime in [
            AgentSessionState::Running,
            AgentSessionState::Streaming,
            AgentSessionState::ToolRunning,
        ] {
            let facts = session(runtime, false);
            assert_eq!(
                generation(Some(&facts), false, false),
                Generation::Generating
            );
        }
        for runtime in [
            AgentSessionState::WaitingForInput,
            AgentSessionState::Interrupted,
            AgentSessionState::Failed,
            AgentSessionState::Exited,
            AgentSessionState::Archived,
        ] {
            let facts = session(runtime, false);
            assert_eq!(generation(Some(&facts), false, false), Generation::Idle);
        }
        let starting = session(AgentSessionState::Starting, false);
        assert_eq!(
            generation(Some(&starting), false, false),
            Generation::Starting
        );
    }

    #[test]
    fn waiting_on_the_person_outranks_every_busy_signal() {
        let working = session(AgentSessionState::Running, false);
        assert_eq!(generation(Some(&working), true, true), Generation::Idle);
    }
}
