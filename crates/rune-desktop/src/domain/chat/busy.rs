//! Whether a chat as a whole is still working, and the moment it stops.
//!
//! [`generation`] answers for the main agent only. A chat is not done just
//! because the main agent's turn ended: a subagent can still be running, and
//! the main agent picks its result up when it lands. A chat that chimes
//! while a subagent is mid-flight teaches people to ignore the chime, so
//! "finished" here means the main agent is idle *and* no subagent is running.
//!
//! [`Edges`] turns that into one event per busy-to-idle change of a chat:
//! the finished edge, which sets the "finished, not seen" mark and plays the
//! sound.

use std::collections::HashMap;

use super::generation::{Generation, SessionFacts, generation};

/// What decides whether a chat is busy, as last read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub session: Option<SessionFacts>,
    /// A message was sent and no session has been announced yet.
    pub launching: bool,
    /// The agent asked something and waits for the answer.
    pub blocked_on_user: bool,
    /// Subagents the daemon reports as still running.
    pub active_subagents: usize,
}

impl Facts {
    /// What the main agent is doing.
    #[must_use]
    pub const fn generation(&self) -> Generation {
        generation(self.session.as_ref(), self.launching, self.blocked_on_user)
    }

    /// Whether the chat as a whole is working.
    #[must_use]
    pub const fn busy(&self) -> bool {
        if !matches!(self.generation(), Generation::Idle) {
            return true;
        }
        // Subagents only count while their session is alive. A card the
        // agent never closed would otherwise keep a dead chat busy for
        // ever, and nobody would hear it finish.
        self.session.is_some() && self.active_subagents > 0
    }
}

/// How far a reading of a chat can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Current: nothing newer is known to be on its way. Only a settled
    /// reading may call a chat finished.
    Settled,
    /// Something newer is being read. A busy reading still counts; an idle
    /// one is ignored, so it neither fires nor wipes a busy baseline.
    Stale,
}

/// One falling-edge detector per chat.
///
/// The first reading of a chat only sets a baseline, so opening the app,
/// reconnecting, or reading an already idle chat never fires; idle readings
/// after the edge never fire again.
#[derive(Debug, Default)]
pub struct Edges {
    last: HashMap<i64, bool>,
}

impl Edges {
    /// Take a reading of chat `thread_id`. True exactly once per change
    /// from busy to idle.
    pub fn observe(&mut self, thread_id: i64, busy: bool, reading: Reading) -> bool {
        if !busy && reading == Reading::Stale {
            return false;
        }
        self.last.insert(thread_id, busy) == Some(true) && !busy
    }

    /// The daemon says a turn ran in this chat, so it was busy whatever the
    /// readings saw: a short turn can start and end between two of them.
    pub fn note_busy(&mut self, thread_id: i64) {
        self.last.insert(thread_id, true);
    }

    /// Whether the last reading of this chat was busy.
    #[must_use]
    pub fn was_busy(&self, thread_id: i64) -> bool {
        self.last.get(&thread_id).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::session_state::AgentSessionState;

    use super::{Edges, Facts, Reading};
    use crate::domain::chat::{Generation, SessionFacts};

    const THREAD: i64 = 7;

    const fn session(runtime: AgentSessionState, ready: bool) -> SessionFacts {
        SessionFacts {
            id: 1,
            runtime,
            ready,
        }
    }

    const IDLE: Facts = Facts {
        session: Some(session(AgentSessionState::WaitingForInput, true)),
        launching: false,
        blocked_on_user: false,
        active_subagents: 0,
    };
    const NO_SESSION: Facts = Facts {
        session: None,
        launching: false,
        blocked_on_user: false,
        active_subagents: 0,
    };
    const LAUNCHING: Facts = Facts {
        launching: true,
        ..NO_SESSION
    };
    const STARTING: Facts = Facts {
        session: Some(session(AgentSessionState::Starting, false)),
        ..IDLE
    };
    const RUNNING: Facts = Facts {
        session: Some(session(AgentSessionState::Running, false)),
        ..IDLE
    };
    const STREAMING: Facts = Facts {
        session: Some(session(AgentSessionState::Streaming, false)),
        ..IDLE
    };
    const TOOL: Facts = Facts {
        session: Some(session(AgentSessionState::ToolRunning, false)),
        ..IDLE
    };
    /// The agent asked something: its session still reports a turn in flight.
    const ASKING: Facts = Facts {
        blocked_on_user: true,
        ..RUNNING
    };
    const SUBAGENT_OUTLIVES_TURN: Facts = Facts {
        active_subagents: 1,
        ..IDLE
    };
    const ASKING_WITH_SUBAGENT: Facts = Facts {
        active_subagents: 1,
        ..ASKING
    };
    /// A subagent card nobody closed, in a chat whose session is gone.
    const DEAD_WITH_OPEN_CARD: Facts = Facts {
        active_subagents: 2,
        ..NO_SESSION
    };
    const FAILED: Facts = Facts {
        session: Some(session(AgentSessionState::Failed, false)),
        ..IDLE
    };
    const INTERRUPTED: Facts = Facts {
        session: Some(session(AgentSessionState::Interrupted, false)),
        ..IDLE
    };

    #[test]
    fn each_reading_maps_to_one_state() {
        let table = [
            ("parked session", IDLE, Generation::Idle, false),
            ("no session", NO_SESSION, Generation::Idle, false),
            ("first send", LAUNCHING, Generation::Starting, true),
            ("session coming up", STARTING, Generation::Starting, true),
            ("running", RUNNING, Generation::Generating, true),
            ("streaming", STREAMING, Generation::Generating, true),
            ("running a tool", TOOL, Generation::Generating, true),
            ("asking the person", ASKING, Generation::Idle, false),
            (
                "turn over, subagent running",
                SUBAGENT_OUTLIVES_TURN,
                Generation::Idle,
                true,
            ),
            (
                "asking, subagent running",
                ASKING_WITH_SUBAGENT,
                Generation::Idle,
                true,
            ),
            (
                "dead chat, open card",
                DEAD_WITH_OPEN_CARD,
                Generation::Idle,
                false,
            ),
            ("failed", FAILED, Generation::Idle, false),
            ("interrupted", INTERRUPTED, Generation::Idle, false),
        ];
        for (name, facts, generation, busy) in table {
            assert_eq!(facts.generation(), generation, "{name}: main agent");
            assert_eq!(facts.busy(), busy, "{name}: whole chat");
        }
    }

    /// One thing that happens to a chat between frames.
    #[derive(Clone, Copy)]
    enum Step {
        /// A read with nothing newer on its way.
        Settled(Facts),
        /// A read that is already out of date.
        Stale(Facts),
        /// The daemon announced the end of a turn.
        TurnCompleted,
    }

    fn edges(steps: &[Step]) -> Vec<usize> {
        let mut detector = Edges::default();
        let mut fired = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            let edge = match *step {
                Step::Settled(facts) => detector.observe(THREAD, facts.busy(), Reading::Settled),
                Step::Stale(facts) => detector.observe(THREAD, facts.busy(), Reading::Stale),
                Step::TurnCompleted => {
                    detector.note_busy(THREAD);
                    false
                }
            };
            if edge {
                fired.push(index);
            }
        }
        fired
    }

    #[test]
    fn each_sequence_has_exactly_the_finished_edges_it_should() {
        use Step::{Settled, Stale, TurnCompleted};
        let table: [(&str, &[Step], &[usize]); 14] = [
            ("opening an idle chat", &[Settled(IDLE), Settled(IDLE)], &[]),
            (
                "opening a chat that is working",
                &[Settled(RUNNING), Settled(STREAMING)],
                &[],
            ),
            (
                "a whole turn",
                &[
                    Settled(IDLE),
                    Settled(STARTING),
                    Settled(RUNNING),
                    Settled(TOOL),
                    Settled(STREAMING),
                    Settled(IDLE),
                    Settled(IDLE),
                ],
                &[5],
            ),
            (
                "first send into a chat with no session",
                &[
                    Settled(NO_SESSION),
                    Settled(LAUNCHING),
                    Settled(STARTING),
                    Settled(RUNNING),
                    Settled(IDLE),
                ],
                &[4],
            ),
            (
                "a turn too short for any read to see it busy",
                &[Settled(IDLE), TurnCompleted, Settled(IDLE)],
                &[2],
            ),
            (
                "the end of a turn read while more is on its way",
                &[Settled(RUNNING), Stale(IDLE), Stale(IDLE), Settled(IDLE)],
                &[3],
            ),
            (
                "a stale idle read does not wipe the busy baseline",
                &[
                    Settled(RUNNING),
                    Stale(IDLE),
                    Settled(RUNNING),
                    Settled(IDLE),
                ],
                &[3],
            ),
            (
                "a stale read still records busy",
                &[Settled(IDLE), Stale(RUNNING), Settled(IDLE)],
                &[2],
            ),
            (
                "a subagent outlives the turn",
                &[
                    Settled(RUNNING),
                    TurnCompleted,
                    Settled(SUBAGENT_OUTLIVES_TURN),
                    Settled(SUBAGENT_OUTLIVES_TURN),
                    Settled(RUNNING),
                    Settled(IDLE),
                ],
                &[5],
            ),
            (
                "parking on a question",
                &[Settled(RUNNING), Settled(ASKING), Settled(ASKING)],
                &[1],
            ),
            (
                "parking on a question while a subagent runs",
                &[
                    Settled(RUNNING),
                    Settled(ASKING_WITH_SUBAGENT),
                    Settled(ASKING),
                ],
                &[2],
            ),
            (
                "answering a question starts the next stretch of work",
                &[
                    Settled(RUNNING),
                    Settled(ASKING),
                    Settled(RUNNING),
                    Settled(IDLE),
                ],
                &[1, 3],
            ),
            (
                "the session exits mid-turn",
                &[Settled(RUNNING), Settled(DEAD_WITH_OPEN_CARD)],
                &[1],
            ),
            (
                "two turns",
                &[
                    Settled(RUNNING),
                    Settled(IDLE),
                    Settled(RUNNING),
                    Settled(FAILED),
                    Settled(INTERRUPTED),
                ],
                &[1, 3],
            ),
        ];
        for (name, steps, expected) in table {
            assert_eq!(edges(steps), expected, "{name}");
        }
    }

    #[test]
    fn chats_do_not_share_a_baseline() {
        let mut detector = Edges::default();
        assert!(!detector.observe(1, true, Reading::Settled));
        assert!(!detector.observe(2, false, Reading::Settled));
        assert!(detector.was_busy(1));
        assert!(!detector.was_busy(2));
        assert!(!detector.was_busy(3));
        assert!(detector.observe(1, false, Reading::Settled));
    }
}
