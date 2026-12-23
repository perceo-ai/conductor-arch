//! The terminal dock: the Setup and Run consoles and the terminals.

use crate::screens::workspace::terminal::{Availability, Runnable, ScriptKind};

pub const DOCK: &str = "Terminal dock";
pub const TABS: &str = "Terminal dock tabs";
pub const SETUP: &str = "Setup";
pub const RUN: &str = "Run";
pub const NEW_TERMINAL: &str = "New terminal";
pub const TERMINAL_LIMIT: &str = "Close a terminal to open another";
pub const COLLAPSE: &str = "Collapse terminal dock";
pub const EXPAND: &str = "Expand terminal dock";
pub const DISMISS: &str = "Dismiss";

pub const SETUP_SCRIPT: &str = "Setup script";
pub const RUN_SCRIPT: &str = "Run script";
pub const RUNNING: &str = "Running";
pub const RUNNING_HELP: &str = "The run script is running";
pub const RUN_SETUP: &str = "Run setup";
pub const START_RUN: &str = "Start run";
pub const STOP_RUN: &str = "Stop run";
pub const STARTING: &str = "Starting…";
pub const STOPPING: &str = "Stopping…";
pub const ADD_PROMPT_TO_CHAT: &str = "Add prompt to chat";
pub const RUN_STOPPED: &str = "Run script stopped";
pub const OPEN_A_CHAT_FIRST: &str = "Open a chat to add this prompt to";
pub const LOADING: &str = "Loading…";
pub const RUN_OUTPUT: &str = "Run script output";
pub const SCRIPTS: &str = "Configured run scripts";
pub const DEFAULT_SCRIPT: &str = "Default";
pub const SETUP_HINT: &str = "No setup script yet. An agent can write one from this prompt:";
pub const RUN_HINT: &str =
    "No run script output yet. An agent can write a run script from this prompt:";
pub const NO_PROMPT: &str = "Nothing to show yet";

pub const LOCAL: &str = "This machine";
pub const LOCAL_AND_CLOUD: &str = "This machine and cloud";
pub const CLOUD_ONLY: &str = "Cloud only";
pub const NOWHERE: &str = "Unavailable";
pub const STARTS_BY_DEFAULT: &str = "The default script";
pub const RUNS_HERE: &str = "Can run on this machine";
pub const NOT_HERE: &str = "Cannot run on this machine";

pub const TERMINAL_STARTING: &str = "Starting terminal…";
pub const LEAVE_HINT: &str = "Shift+Escape moves focus out of the terminal";
pub const KEEP_OPEN: &str = "Keep open";
pub const CLOSE_TERMINAL: &str = "Close terminal";
pub const SHELL_ENDED: &str = "The shell has ended. Close this terminal or open a new one.";

/// The name of a terminal tab: "Terminal 2".
#[must_use]
pub fn terminal(number: usize) -> String {
    format!("Terminal {number}")
}

/// The label of a terminal tab's close button.
#[must_use]
pub fn close(number: usize) -> String {
    format!("Close terminal {number}")
}

/// The question before closing a terminal whose shell is running.
#[must_use]
pub fn confirm_close(number: usize) -> String {
    format!("Close terminal {number}? Anything running in it will stop.")
}

/// Shown where the screen would be when the shell did not start.
#[must_use]
pub fn start_failed_terminal(reason: &str) -> String {
    format!("The terminal could not start: {reason}")
}

/// The line under a screen whose shell has ended.
#[must_use]
pub fn exited(code: Option<i32>) -> String {
    match code {
        Some(0) | None => "The shell has ended".to_owned(),
        Some(code) => format!("The shell ended with an error (exit code {code})"),
    }
}

#[must_use]
pub fn processes_outlived(number: usize) -> String {
    format!("Terminal {number} closed, but something it started is still running.")
}

#[must_use]
pub fn close_failed(number: usize, reason: &str) -> String {
    format!("Terminal {number} could not be stopped: {reason}")
}

#[must_use]
pub const fn heading(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Setup => SETUP_SCRIPT,
        ScriptKind::Run => RUN_SCRIPT,
    }
}

#[must_use]
pub const fn start(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Setup => RUN_SETUP,
        ScriptKind::Run => START_RUN,
    }
}

#[must_use]
pub const fn hint(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Setup => SETUP_HINT,
        ScriptKind::Run => RUN_HINT,
    }
}

#[must_use]
pub const fn started(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Setup => "Setup script started",
        ScriptKind::Run => "Run script started",
    }
}

#[must_use]
pub fn start_failed(kind: ScriptKind, reason: &str) -> String {
    match kind {
        ScriptKind::Setup => format!("The setup script could not start: {reason}"),
        ScriptKind::Run => format!("The run script could not start: {reason}"),
    }
}

#[must_use]
pub fn stop_failed(reason: &str) -> String {
    format!("The run script could not be stopped: {reason}")
}

#[must_use]
pub const fn prompt_added(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Setup => "Setup script prompt added to the chat",
        ScriptKind::Run => "Run script prompt added to the chat",
    }
}

#[must_use]
pub fn prompt_not_added(reason: &str) -> String {
    format!("The prompt could not be added to the chat: {reason}")
}

#[must_use]
pub fn prompt_unavailable(reason: &str) -> String {
    format!("The prompt could not be read: {reason}")
}

#[must_use]
pub const fn availability(availability: Availability) -> &'static str {
    match availability {
        Availability::Local => LOCAL,
        Availability::LocalAndCloud => LOCAL_AND_CLOUD,
        Availability::CloudOnly => CLOUD_ONLY,
        Availability::Nowhere => NOWHERE,
    }
}

/// Why a configured script can or cannot be started from here.
#[must_use]
pub fn runnable(runnable: &Runnable) -> &str {
    match runnable {
        Runnable::Default => STARTS_BY_DEFAULT,
        Runnable::Here => RUNS_HERE,
        Runnable::NotHere(Some(reason)) => reason.as_str(),
        Runnable::NotHere(None) => NOT_HERE,
    }
}
