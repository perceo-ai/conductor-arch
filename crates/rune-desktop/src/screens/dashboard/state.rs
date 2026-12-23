//! What the Dashboard keeps between frames.

use std::collections::BTreeSet;

use crate::domain::BackgroundTaskFacts;
use crate::state::Load;

#[derive(Debug, Default)]
pub struct State {
    /// The repository tab that is showing; `None` is "All". Not remembered
    /// between runs: the board opens on everything.
    pub repository: Option<String>,
    /// Background tasks as last read, oldest first, kept current by the
    /// daemon's announcements.
    pub tasks: Vec<BackgroundTaskFacts>,
    pub tasks_load: Load,
    /// How many announcements have been taken in. A read that started
    /// before the latest one may be older than it.
    pub announced: u64,
    /// `announced` when the read in flight began.
    pub read_began_at: u64,
    /// Whether the tasks have been asked for since this state was made.
    pub asked: bool,
    /// Tasks a cancel is in flight for, so it cannot be asked twice.
    pub cancelling: BTreeSet<i64>,
    /// When the strip next re-reads, on the app clock. Set only while the
    /// Dashboard is showing a task that is still under way.
    pub next_read: Option<f64>,
}
