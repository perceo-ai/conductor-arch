//! The card that registers Archductor's tools with each agent.

pub const TITLE: &str = "Archductor tools for agents";
pub const DETAIL: &str = "Lets agents keep a workspace's summary, names and tasks current from inside a session. Each agent lists the entry beside its other MCP servers, and it can be removed there or here.";
pub const NO_AGENTS: &str = "No agent that can use these tools was found on this machine.";

pub const REGISTER: &str = "Register";
pub const REGISTERING: &str = "Registering…";
pub const REMOVE: &str = "Remove";
pub const REMOVING: &str = "Removing…";

pub const REGISTERED: &str = "Registered with this agent.";
pub const NOT_REGISTERED: &str = "Not registered with this agent.";
pub const NOT_INSTALLED: &str = "This agent is not installed on this machine.";

pub const ALL_TITLE: &str = "Every installed agent";
pub const ALL_DETAIL: &str =
    "Register with all of them at once. Agents that already have the entry get it written again.";
pub const REGISTER_ALL: &str = "Register all";
pub const REMOVE_ALL_TITLE: &str = "Remove from every agent";
pub const REMOVE_ALL_DETAIL: &str = "Agents lose these tools until you register again.";
pub const REMOVE_ALL: &str = "Remove all";

pub const DONE_REGISTER_ALL: &str = "Registered with every installed agent.";
pub const DONE_REMOVE_ALL: &str = "Removed from every agent.";

pub const CONFIRM_REMOVE_TITLE: &str = "Remove Archductor's tools?";
pub const CONFIRM_REMOVE_ALL: &str = "Every agent on this machine loses Archductor's tools. Sessions keep running, but agents can no longer update a workspace's summary or tasks.";

#[must_use]
pub fn confirm_remove(agent: &str) -> String {
    format!(
        "{agent} loses Archductor's tools. Sessions keep running, but {agent} can no longer update a workspace's summary or tasks."
    )
}

#[must_use]
pub fn registered(agent: &str) -> String {
    format!("Registered with {agent}.")
}

#[must_use]
pub fn removed(agent: &str) -> String {
    format!("Removed from {agent}.")
}

/// The agent did not end up where the action meant to leave it. `detail`
/// is what the agent's own command said.
#[must_use]
pub fn did_not_take(agent: &str, detail: &str) -> String {
    if detail.trim().is_empty() {
        format!("{agent} did not accept the change.")
    } else {
        format!("{agent} did not accept the change. {detail}")
    }
}
