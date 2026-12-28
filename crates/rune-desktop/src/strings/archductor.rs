//! The Archductor page and its dialogs: a manager chat that belongs to no
//! workspace, and what it watches.
//!
//! One verb for what an Archductor does: it *watches* workspaces and chats.
//! Electron said "targets", "monitoring" and "watching" for the same thing.

pub const KIND: &str = "Archductor";
pub const LOADING: &str = "Loading Archductor…";
pub const GONE_TITLE: &str = "This Archductor no longer exists";
pub const GONE_DETAIL: &str = "It was deleted, here or from another window.";

/// `Archductor · Claude Code`: what it is and which agent runs it.
#[must_use]
pub fn kind(agent: &str) -> String {
    format!("{KIND} \u{b7} {agent}")
}

// The page's actions.
pub const CHOOSE: &str = "Choose what it watches";
pub const PAUSE: &str = "Pause watching";
pub const RESUME: &str = "Resume watching";
pub const PAUSE_HELP: &str = "Stop posting watch updates into this chat. You can still talk to it.";
pub const RESUME_HELP: &str = "Post watch updates into this chat again";
pub const MORE: &str = "More actions";
pub const RENAME: &str = "Rename…";
pub const DELETE: &str = "Delete…";

// Its status, and behind it what it did lately.
pub const IDLE: &str = "Idle";
pub const ACTIONS: &str = "Latest actions";
pub const ACTIONS_LOADING: &str = "Loading its latest actions…";
pub const ACTIONS_NONE: &str = "It has done nothing yet";
pub const ACTIONS_FAILED: &str = "Couldn't load its latest actions";

/// What a screen reader says for the status button.
#[must_use]
pub fn status(word: &str) -> String {
    format!("{word}. {ACTIONS}")
}

/// The name something had before it was renamed.
#[must_use]
pub fn renamed_from(name: &str) -> String {
    format!("Was \u{201c}{name}\u{201d}")
}

/// The words an action sent.
#[must_use]
pub fn quoted(words: &str) -> String {
    format!("\u{201c}{words}\u{201d}")
}

/// Under an action: `Fix login · berlin · 5m ago`, then `more` about it.
#[must_use]
pub fn action_detail(place: &[&str], ago: &str, more: Option<&str>) -> String {
    let mut parts = place.to_vec();
    parts.push(ago);
    let place = parts.join(" \u{b7} ");
    match more {
        Some(more) => format!("{place}\n{more}"),
        None => place,
    }
}

// The strip of what it watches.
pub const WATCHING: &str = "Watching";
pub const WATCHING_NOTHING: &str = "Nothing yet";
pub const ADD: &str = "Add";
pub const PAUSED: &str = "Watching paused";
/// Lower case: only ever used inside a longer line.
const ALL_CHATS: &str = "all chats";
pub const NOT_FOUND: &str = "Not found";

/// A chat with no title of its own.
#[must_use]
pub fn chat_number(thread_id: i64) -> String {
    format!("Chat #{thread_id}")
}

/// What a screen reader says for a watched workspace.
#[must_use]
pub fn workspace_chip(workspace: &str, state: Option<&str>) -> String {
    match state {
        Some(state) => format!("Workspace {workspace}, {ALL_CHATS}, {state}"),
        None => format!("Workspace {workspace}, {ALL_CHATS}"),
    }
}

/// What a screen reader says for a watched chat.
#[must_use]
pub fn chat_chip(title: &str, workspace: &str, state: Option<&str>) -> String {
    match state {
        Some(state) => format!("Chat {title} in {workspace}, {state}"),
        None => format!("Chat {title} in {workspace}"),
    }
}

// The chat.
pub const INTRO: &str = "An Archductor runs outside every workspace. Tell it what to keep an eye \
    on. It posts what matters here, and works through the archductor command line.";
/// Another agent's model was picked for an Archductor's chat.
#[must_use]
pub fn agent_is_fixed(name: &str, agent: &str) -> String {
    format!("{name} runs on {agent}")
}
pub const AGENT_IS_FIXED_HELP: &str = "Create a new Archductor to use another agent.";

// New Archductor.
pub const NEW_TITLE: &str = "New Archductor";
pub const NEW_DETAIL: &str = "A chat that watches workspaces and chats for you.";
pub const NAME: &str = "Name";
pub const NAME_PLACEHOLDER: &str = "Release captain";
pub const NAME_NEEDED: &str = "Give it a name";
pub const INSTRUCTIONS: &str = "Standing instructions";
pub const INSTRUCTIONS_PLACEHOLDER: &str =
    "Keep the release lanes moving. Tell me only when something needs a decision.";
pub const INSTRUCTIONS_HELP: &str = "Optional. Sent as the first message.";
pub const WATCH: &str = "Watch";
pub const WATCH_HELP: &str = "Optional. You can change what it watches at any time.";
pub const CHOOSE_SHORT: &str = "Choose…";
pub const CREATE: &str = "Create Archductor";
pub const CREATING: &str = "Creating…";
pub const CREATE_WHAT: &str = "Creating the Archductor";
pub const USE_THESE: &str = "Use these";
pub const BACK: &str = "Back";

// What it watches.
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving…";
pub const SAVE_WHAT: &str = "Saving what it watches";
pub const FILTER: &str = "Filter workspaces and chats";
pub const PICKER: &str = "Workspaces and chats to watch";
pub const PICKER_HELP: &str = "A workspace covers all its chats, including ones started later. \
    Pick single chats to watch just those.";
pub const IMPLIED: &str =
    "Covered by the whole workspace. Unpick the workspace to pick single chats.";
pub const NO_MATCH: &str = "Nothing matches the filter";
pub const NO_WORKSPACES: &str = "No open workspaces to watch yet";
pub const NOTHING_PICKED: &str = "Nothing picked";
pub const LOADING_CHATS: &str = "Loading chats…";
pub const CHATS_INCOMPLETE: &str =
    "Some chats couldn't be listed, so only their workspaces are shown.";

#[must_use]
pub fn watch_title(name: &str) -> String {
    format!("What should {name} watch?")
}

/// Under a workspace row: how many of its chats are covered.
#[must_use]
pub fn covers(picked: Option<usize>, total: usize) -> String {
    match picked {
        None => format!("{ALL_CHATS} \u{b7} {total}"),
        Some(picked) => format!("{picked} of {} picked", count(total, "chat")),
    }
}

/// The footer line: `2 workspaces · 1 chat`.
#[must_use]
pub fn picked(workspaces: usize, chats: usize) -> String {
    match (workspaces, chats) {
        (0, 0) => NOTHING_PICKED.to_owned(),
        (workspaces, 0) => count(workspaces, "workspace"),
        (0, chats) => count(chats, "chat"),
        (workspaces, chats) => format!(
            "{} \u{b7} {}",
            count(workspaces, "workspace"),
            count(chats, "chat")
        ),
    }
}

fn count(number: usize, thing: &str) -> String {
    if number == 1 {
        format!("1 {thing}")
    } else {
        format!("{number} {thing}s")
    }
}

// Watch updates the background service posts into the chat.
pub const WATCH_UPDATE: &str = "Watch update";
pub const NOW_WATCHING: &str = "What it watches changed";
pub const WATCHING_NOTHING_NOW: &str = "No longer watching anything";

#[must_use]
pub fn watch_changes(changes: usize) -> String {
    format!("{WATCH_UPDATE} \u{b7} {}", count(changes, "change"))
}

#[cfg(test)]
mod tests {
    use super::{covers, picked};

    #[test]
    fn counts_read_as_words() {
        assert_eq!(picked(0, 0), "Nothing picked");
        assert_eq!(picked(1, 0), "1 workspace");
        assert_eq!(picked(2, 1), "2 workspaces \u{b7} 1 chat");
        assert_eq!(covers(None, 3), "all chats \u{b7} 3");
        assert_eq!(covers(Some(1), 3), "1 of 3 chats picked");
    }
}
