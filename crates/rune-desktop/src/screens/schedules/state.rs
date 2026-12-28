//! What the Schedules page keeps.

use std::collections::{BTreeMap, BTreeSet};

use archductor_core::schedules::{Schedule, ScheduleRun, Schedules};

use crate::state::Resource;

#[derive(Default)]
pub struct State {
    pub list: Resource<Schedules>,
    /// The runs of each schedule whose history is open.
    pub histories: BTreeMap<i64, Resource<Vec<ScheduleRun>>>,
    /// The schedules with a request on its way; `None` stands for all of them.
    pub busy: BTreeSet<Option<i64>>,
}

impl State {
    #[must_use]
    pub fn schedule(&self, id: i64) -> Option<&Schedule> {
        let schedules = &self.list.value()?.schedules;
        schedules.iter().find(|schedule| schedule.id == id)
    }
}
