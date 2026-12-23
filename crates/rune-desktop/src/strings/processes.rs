//! The Processes panel.

use super::count;

pub const RUN_SCRIPT: &str = "Run script";
pub const NO_RUN_SCRIPT: &str = "This repository has no run script yet.";
pub const NOT_RUNNABLE: &str = "The run script cannot be started in this workspace.";
pub const RUNNING_NOW: &str = "The run script is running.";
pub const RUN: &str = "Run";
pub const STARTING: &str = "Starting…";
pub const STOP: &str = "Stop";
pub const STOPPING: &str = "Stopping…";
pub const RUN_STARTED: &str = "The run script started.";
pub const RUN_STOPPED: &str = "The run script stopped.";

pub const SPOTLIGHT: &str = "Spotlight";
pub const SPOTLIGHT_DETAIL: &str = "Copies this workspace's changes into the repository's own \
     folder, so an app already running there shows them.";
pub const SPOTLIGHT_ON: &str = "On";
pub const SPOTLIGHT_OFF: &str = "Off";
pub const START_SPOTLIGHT: &str = "Start spotlight";
pub const STOP_SPOTLIGHT: &str = "Stop spotlight";
pub const SPOTLIGHT_STARTED: &str = "Spotlight is on.";
pub const SPOTLIGHT_STOPPED: &str = "Spotlight is off. The repository's folder is as it was.";

pub const CLEAN_UP: &str = "Stale processes";
pub const CLEAN_UP_DETAIL: &str = "Marks processes that ended without saying so as stopped, in \
     every workspace.";
pub const CLEAN_UP_BUTTON: &str = "Clean up";
pub const CLEANING_UP: &str = "Cleaning up…";
pub const NOTHING_STALE: &str = "Nothing was stale.";

pub const LIST: &str = "Processes";
pub const EMPTY: &str = "Nothing has run in this workspace yet.";
pub const SETUPS: &str = "Setup runs";
pub const RUNS: &str = "Runs";
pub const CHECKS: &str = "Checks";
pub const SESSIONS: &str = "Agent sessions";
pub const RUNNING: &str = "Running";
pub const STOPPED: &str = "Stopped";
pub const EXITED: &str = "Finished";
pub const UNKNOWN_STATUS: &str = "Unknown";

pub const RUN_LOG: &str = "Latest run output";
pub const NO_RUN_LOG: &str = "The run script has not written anything yet.";
pub const REFRESH_LOG: &str = "Refresh run output";

#[must_use]
pub fn cleaned_up(records: usize) -> String {
    format!(
        "Cleaned up {}.",
        count(records, "stale record", "stale records")
    )
}

/// How a finished process ended.
#[must_use]
pub fn exit_code(code: i32) -> String {
    if code == 0 {
        "Finished without errors".to_owned()
    } else {
        format!("Failed with exit code {code}")
    }
}

#[must_use]
pub fn process_number(pid: u32) -> String {
    format!("Process {pid}")
}

/// What a screen reader says for one process.
#[must_use]
pub fn row(what: &str, status: &str) -> String {
    format!("{what}: {status}")
}

/// Lines of output before the ones shown.
#[must_use]
pub fn earlier_lines(hidden: usize) -> String {
    format!(
        "{} not shown.",
        count(hidden, "earlier line", "earlier lines")
    )
}

#[must_use]
pub fn not_listed(reason: &str) -> String {
    format!("These could not be listed. {reason}")
}

#[must_use]
pub fn not_started(reason: &str) -> String {
    format!("The run script did not start. {reason}")
}

#[must_use]
pub fn not_stopped(reason: &str) -> String {
    format!("The run script did not stop. {reason}")
}

#[must_use]
pub fn spotlight_failed(reason: &str) -> String {
    format!("Spotlight did not change. {reason}")
}

#[must_use]
pub fn not_cleaned_up(reason: &str) -> String {
    format!("Stale processes were not cleaned up. {reason}")
}

/// Several facts about one process, on one line.
#[must_use]
pub fn facts(facts: &[String]) -> String {
    facts.join(" · ")
}
