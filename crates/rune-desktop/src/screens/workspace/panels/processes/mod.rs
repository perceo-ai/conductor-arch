//! The Processes panel: start and stop the run script, read its output,
//! turn spotlight on and off, list what the workspace has run, and clean up
//! records of processes that ended without saying so.

#[cfg(test)]
mod tests;
mod update;
mod view;

use archductor_core::archcar::protocol::ArchcarRunScript;

use super::Resource;
use crate::domain::processes::ProcessList;
use crate::ui::AsyncAction;

pub use update::{Msg, update};
pub use view::view;

/// What the panel is doing, for the words shown while it runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Job {
    #[default]
    Run,
    Stop,
    Spotlight,
    CleanUp,
}

#[derive(Default)]
pub struct State {
    pub processes: Resource<ProcessList>,
    /// The latest run's output, as the daemon sent it.
    pub log: Resource<String>,
    /// Whether spotlight is on.
    pub spotlight: Resource<bool>,
    pub scripts: Resource<Vec<ArchcarRunScript>>,
    /// How the last action went.
    pub action: AsyncAction,
    pub job: Job,
}

impl State {
    /// The script the Run button starts: the repository's default.
    #[must_use]
    pub fn run_script(&self) -> Option<&ArchcarRunScript> {
        let scripts = self.scripts.value()?;
        scripts.iter().find(|script| script.default).or_else(|| scripts.first())
    }
}
