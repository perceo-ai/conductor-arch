//! Host setup: the words the cards share, and one module of copy per card.
//!
//! The status words below are the whole vocabulary: a card's pill says one
//! of them, never a word of its own, so "Ready" means the same thing on
//! every card.

#[path = "host_daemon_update.rs"]
pub mod daemon_update;
#[path = "host_mcp.rs"]
pub mod mcp;
#[path = "host_pairing.rs"]
pub mod pairing;
#[path = "host_readiness.rs"]
pub mod readiness;
#[path = "host_service.rs"]
pub mod service;
#[path = "host_skills.rs"]
pub mod skills;
#[path = "host_usage.rs"]
pub mod usage;

pub const TITLE: &str = "Machine setup";
pub const SECTIONS: &str = "Setup sections";
pub const MACHINE: &str = "Machine";
pub const AGENTS: &str = "Agents";
pub const USAGE: &str = "Usage";

/// Several names as a list: "Claude, Codex".
#[must_use]
pub fn names(names: &[String]) -> String {
    names.join(", ")
}

/// The one refresh verb.
pub const REFRESH: &str = "Refresh";
pub const LOADING: &str = "Loading…";
pub const TRY_AGAIN: &str = "Try again";

// ---- The status vocabulary ----
pub const READY: &str = "Ready";
pub const NEEDS_ATTENTION: &str = "Needs attention";
pub const NOT_SET_UP: &str = "Not set up";
pub const RUNNING: &str = "Running";
pub const STOPPED: &str = "Stopped";
pub const ON: &str = "On";
pub const OFF: &str = "Off";
pub const WORKING: &str = "Working";
pub const UNAVAILABLE: &str = "Unavailable";

/// The line under the page title, naming the machine the cards describe.
#[must_use]
pub fn detail(machine: &str) -> String {
    format!("{machine}: what it needs to run agents, and how it is doing.")
}

#[must_use]
pub fn could_not_load(reason: &str) -> String {
    format!("This could not be loaded. {reason}")
}
