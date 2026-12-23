//! What the attention screen keeps.

use super::model::Queue;
use crate::state::{Deadline, Resource};

#[derive(Debug, Default)]
pub struct State {
    /// The queue as last read, and how its reads stand.
    pub queue: Resource<Queue>,
    /// The window a burst of daemon events waits in before one read.
    pub debounce: Deadline,
    /// The next read with nothing to prompt it.
    pub poll: Deadline,
    /// The next time "as of" is worked out again.
    pub clock: Deadline,
    /// This computer's time when "as of" was last worked out, in seconds
    /// since 1970.
    pub now: i64,
}

impl State {
    /// A read is queued or under way, so what is on show is about to be
    /// replaced and must not be presented as final.
    #[must_use]
    pub const fn is_behind(&self) -> bool {
        self.queue.is_reading() || self.queue.is_owed() || self.debounce.is_set()
    }
}
