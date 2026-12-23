//! What the achievements screen keeps.

use std::collections::BTreeSet;

use archductor_core::achievements::AchievementsSummary;

use super::model::Tab;
use crate::state::{Deadline, Resource};

#[derive(Debug, Default)]
pub struct State {
    /// The summary as last read, and how its reads stand.
    pub summary: Resource<AchievementsSummary>,
    /// Running while the summary is fresh enough to show without reading.
    pub fresh: Deadline,
    pub tab: Tab,
    /// Locked cards are shown unless the person hides them.
    pub hide_locked: bool,
    /// The achievements whose "What counts" is open, by id.
    pub explained: BTreeSet<String>,
}
