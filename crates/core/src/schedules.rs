//! Schedules: a saved prompt that runs at set times, on this machine.
//!
//! A run opens a new workspace, or sends the prompt to a chat there is. Every
//! due time is saved before anything starts and belongs to one run, so a
//! restart can lose a run but never start it twice.
//!
//! Only a person makes, changes or runs a schedule: each one spends usage
//! again and again. An agent may look and pause; the daemon sees to that. A
//! run never merges anything and cannot ship a branch.

use anyhow::Result;
use serde::{Deserialize, Serialize};

pub mod run;
mod store;
mod tidy;
pub mod times;

pub use times::{Weekday, When};

/// Runs at work at the same time, over all schedules.
pub const AT_ONCE: usize = 2;
/// How late a run may still begin, on a machine that slept or was off.
pub const LATEST_START_SECONDS: i64 = 12 * 60 * 60;
/// How long the agent of a run may work. After that it counts as stuck: it is
/// stopped, so that it cannot keep the other schedules waiting.
pub const LONGEST_WORK_SECONDS: i64 = 3 * 60 * 60;
/// Failures in a row after which a schedule pauses itself.
pub const FAILURES_BEFORE_PAUSE: i64 = 3;
/// Workspaces with changes that stay open, for each schedule.
pub const WORKSPACES_KEPT: usize = 5;
/// Runs kept in the history of each schedule.
pub const RUNS_KEPT: i64 = 200;

/// Where the prompt goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// A new workspace of the repository each time, with its own agent.
    NewWorkspace {
        repository: String,
        /// `claude` or `codex`.
        provider: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Open a draft pull request from what the agent changed.
        #[serde(default)]
        draft_pr: bool,
    },
    /// The same chat every time, which remembers the runs before.
    Chat { thread_id: i64 },
}

/// What a person decides about a schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleSpec {
    pub name: String,
    pub prompt: String,
    pub when: When,
    pub target: Target,
}

impl ScheduleSpec {
    /// The same, tidied up, or what is wrong with it.
    pub fn checked(mut self) -> Result<Self> {
        self.name = self.name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.prompt = self.prompt.trim().to_owned();
        anyhow::ensure!(!self.name.is_empty(), "A schedule needs a name");
        anyhow::ensure!(
            self.name.chars().count() <= 60,
            "The name of a schedule has at most 60 characters"
        );
        anyhow::ensure!(!self.prompt.is_empty(), "A schedule needs a prompt");
        self.when = self.when.checked()?;
        if let Target::NewWorkspace {
            provider, model, ..
        } = &mut self.target
        {
            anyhow::ensure!(
                matches!(provider.as_str(), "claude" | "codex"),
                "A schedule needs claude or codex, not `{provider}`"
            );
            *model = model
                .take()
                .map(|model| model.trim().to_owned())
                .filter(|model| !model.is_empty());
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// Due, and waiting for another run to finish or for the machine to settle.
    Waiting,
    Working,
    Done,
    Failed,
    /// The person ended it.
    Stopped,
    /// Not begun, since the run before it was still going or it was paused.
    Skipped,
    /// The machine slept, was off or was busy for too long.
    Missed,
    /// Archductor ended while starting it, so what became of it is not known.
    Lost,
}

impl RunState {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Working => "working",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Skipped => "skipped",
            Self::Missed => "missed",
            Self::Lost => "lost",
        }
    }

    /// A word from a newer version is not something to go on with.
    fn from_stored(word: &str) -> Self {
        match word {
            "waiting" => Self::Waiting,
            "working" => Self::Working,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "stopped" => Self::Stopped,
            "skipped" => Self::Skipped,
            "missed" => Self::Missed,
            _ => Self::Lost,
        }
    }

    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Waiting | Self::Working)
    }
}

/// All times are epoch seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRun {
    pub id: i64,
    pub schedule_id: i64,
    pub due_at: i64,
    /// Asked for by the person with "Run now".
    #[serde(default)]
    pub by_hand: bool,
    pub state: RunState,
    /// Where it stands or why it ended, for a person.
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<i64>,
    /// The beginning of what the agent said last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Waits for a usage limit or for the person, and lets others go first.
    #[serde(default)]
    pub held: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: i64,
    #[serde(flatten)]
    pub spec: ScheduleSpec,
    /// Where it runs, in words: a repository, or a chat and its workspace.
    pub place: String,
    pub paused: bool,
    /// Why it paused itself. Absent when a person or an agent paused it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_because: Option<String>,
    /// When it runs next. Absent while it, or everything, is paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_at: Option<i64>,
    /// The run at work or waiting, else the last one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<ScheduleRun>,
}

/// Every schedule, the one that runs next first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedules {
    pub schedules: Vec<Schedule>,
    /// Since when nothing runs by itself, if everything is paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_paused_since: Option<i64>,
}

#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod times_tests;
