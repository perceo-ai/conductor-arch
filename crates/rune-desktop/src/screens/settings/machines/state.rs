//! What the machines feature remembers between frames.

use rune::TextEdit;

use crate::daemon::machines::Machines;
use crate::daemon::transfer::{Job, Progress, Step};
use crate::daemon::{DaemonId, Nearby};
use crate::state::Load;

/// Where adding a machine stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Adding {
    #[default]
    Idle,
    /// Waiting for the machine to answer.
    Connecting,
    /// Why it was not added, written for people.
    Failed(String),
}

/// The add-machine form. There is one, wherever it is opened from.
pub struct Form {
    pub address: TextEdit,
    pub token: TextEdit,
    pub name: TextEdit,
    pub adding: Adding,
    /// Machines found on the person's Tailscale network.
    pub nearby: Vec<Nearby>,
    /// Whether that search is still running.
    pub looking: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            address: TextEdit::new(""),
            token: TextEdit::new(""),
            name: TextEdit::new(""),
            adding: Adding::Idle,
            nearby: Vec::new(),
            looking: false,
        }
    }
}

/// Where a copy or move stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Running,
    /// Agents are still working at the source; nothing has changed. Holds
    /// how many.
    AgentsRunning(usize),
    /// The target has no copy of the repository; nothing has changed there.
    NoRepository,
    /// Why it stopped, written for people.
    Failed(String),
}

/// One copy or move the person started. It outlives its dialog: closing the
/// dialog hides it, and the outcome then arrives as a toast.
pub struct Flow {
    /// Tells this flow's late answers from a newer flow's.
    pub id: u64,
    pub job: Job,
    /// What the target machine is called.
    pub machine: String,
    /// The step of a move that is running.
    pub step: Option<Step>,
    /// The steps of a move that have finished.
    pub progress: Progress,
    pub stage: Stage,
    /// Where to clone the repository on the target, when asked.
    pub folder: TextEdit,
}

/// Everything the machines feature keeps. It belongs to the machine the app
/// shows and starts empty again after a switch.
#[derive(Default)]
pub struct State {
    pub load: Load,
    pub machines: Option<Machines>,
    /// The saved machine being forgotten, by id.
    pub forgetting: Option<String>,
    pub form: Form,
    pub flow: Option<Flow>,
    pub(super) flows_started: u64,
}

impl State {
    /// The machine the environment pins the app to, when it does.
    #[must_use]
    pub fn pinned_to(&self) -> Option<&str> {
        match self.machines.as_ref().map(|machines| &machines.selected) {
            Some(DaemonId::EnvPinned(address)) => Some(address),
            _ => None,
        }
    }

    /// The flow with this id, if it is still the current one.
    pub(super) fn flow_mut(&mut self, id: u64) -> Option<&mut Flow> {
        self.flow.as_mut().filter(|flow| flow.id == id)
    }
}
