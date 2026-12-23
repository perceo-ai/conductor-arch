//! The skills card and the dialog that syncs skills and MCP servers across
//! a machine's agents.

pub const TITLE: &str = "Skills";
pub const DETAIL: &str = "The skills and MCP servers this machine's agents have, and keeping them the same across agents.";
pub const USE_HINT: &str = "Type / in a chat to use one.";
pub const EMPTY_TITLE: &str = "No skills yet";
pub const EMPTY_DETAIL: &str = "Skills installed for any agent on this machine show up here.";
pub const PLUGIN: &str = "From a plugin";
pub const IN_SYNC: &str = "Every agent has the same skills and MCP servers.";
pub const OPEN_SYNC: &str = "Sync across agents…";

/// The line under the card title: how many skills the machine has.
#[must_use]
pub fn count(skills: usize) -> String {
    match skills {
        1 => format!("1 skill installed across this machine's agents. {USE_HINT}"),
        many => format!("{many} skills installed across this machine's agents. {USE_HINT}"),
    }
}

/// How far the agents are from agreeing.
#[must_use]
pub fn pending(changes: usize) -> String {
    match changes {
        1 => "1 change would bring every agent into sync.".to_owned(),
        many => format!("{many} changes would bring every agent into sync."),
    }
}

/// Which agents have a skill: "Available to Claude, Codex".
#[must_use]
pub fn available_to(agents: &str) -> String {
    format!("Available to {agents}")
}

// ---- The sync dialog ----
pub const SYNC_TITLE: &str = "Sync skills and MCP servers";
pub const SYNC_INTO: &str = "Sync into";
pub const SYNC_ITEMS: &str = "What to sync";
pub const SYNC_PREVIEW: &str = "What will be written";
pub const SKILL: &str = "Skill";
pub const SERVER: &str = "MCP server";
pub const OTHER: &str = "Other";
pub const NOTHING_TO_SYNC: &str = "There are no skills or MCP servers on this machine to sync.";
pub const NOTHING_TO_WRITE: &str = "Nothing to write. Every chosen agent already matches.";
pub const NOTHING_CHOSEN: &str = "Choose at least one agent and one thing to sync.";
pub const READING_PLAN: &str = "Working out what would change…";
pub const OVERWRITE: &str = "Replaces the existing file. A backup is kept beside it.";
pub const SYNCING: &str = "Syncing…";
pub const SYNC_NOTHING: &str = "Nothing to sync";
pub const ALREADY_IN_SYNC: &str = "Everything was already in sync.";

/// The sentence under the dialog title: where this writes, and that it is
/// safe to run. `remote` is the connected machine's name when it is not
/// this computer.
#[must_use]
pub fn sync_where(remote: Option<&str>) -> String {
    let machine = remote.unwrap_or("this machine");
    format!(
        "Writes to each agent's own configuration on {machine}. Nothing is deleted, and a file that is replaced is backed up first."
    )
}

/// What an item's checkbox says after its kind: "Skill · adds to Codex".
#[must_use]
pub fn item_state(kind: &str, missing_from: &str) -> String {
    if missing_from.is_empty() {
        format!("{kind} · in sync")
    } else {
        format!("{kind} · adds to {missing_from}")
    }
}

/// One planned write: "review → Codex".
#[must_use]
pub fn write_line(item: &str, agent: &str) -> String {
    format!("{item} → {agent}")
}

/// The button that applies the plan.
#[must_use]
pub fn sync_changes(changes: usize) -> String {
    match changes {
        1 => "Sync 1 change".to_owned(),
        many => format!("Sync {many} changes"),
    }
}

/// The toast after a sync that wrote something.
#[must_use]
pub fn synced(items: usize) -> String {
    match items {
        1 => "Synced 1 item.".to_owned(),
        many => format!("Synced {many} items."),
    }
}

#[must_use]
pub fn sync_failed(reason: &str) -> String {
    format!("The sync did not finish. {reason}")
}
