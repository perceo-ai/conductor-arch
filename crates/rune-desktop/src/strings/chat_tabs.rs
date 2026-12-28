//! The chat tabs of a workspace: the strip, the closed-chats menu, the
//! screen a new chat opens on, and forking a chat.

use archductor_core::turn_stop::TurnStopCause;

use crate::domain::chat::TabMark;
use crate::strings::count;

/// What a screen reader calls the strip.
pub const TABS_LABEL: &str = "Chats";
/// The one name for a chat that has none yet: the title a chat is opened
/// under, and what its tab says until the agent names it.
pub const NEW_CHAT: &str = "New chat";
pub const CLOSE_FILE: &str = "Close file";
pub const STARTING: &str = "Starting a chat…";
pub const START_FAILED: &str = "A chat could not be started";
pub const CLOSE_FAILED: &str = "The chat could not be closed";
pub const REOPEN_FAILED: &str = "The chat could not be reopened";

pub const CLOSE_WORKING_TITLE: &str = "Close this chat while the agent is working?";
pub const CLOSE_WORKING_DETAIL: &str =
    "The agent keeps going in the background. You can reopen the chat from closed chats.";
pub const CLOSE_CONFIRM: &str = "Close chat";
pub const KEEP_OPEN: &str = "Keep open";

pub const CLOSED_CHATS: &str = "Closed chats";
pub const CLOSED_LOADING: &str = "Loading closed chats…";
pub const NO_CLOSED_CHATS: &str = "No closed chats";
pub const CLOSED_FAILED: &str = "The closed chats could not be read";
pub const TRY_AGAIN: &str = "Try again";

pub const ADD_CHATS: &str = "Add past chats";
pub const NO_PAST_CHATS: &str = "No past chats in this workspace yet.";
pub const ADD_PLANS: &str = "Add plans";
pub const NO_PLANS: &str = "No plans saved in this workspace yet.";
pub const ADD_SUMMARIES: &str = "Add summaries";
pub const NO_SUMMARIES: &str = "No summaries saved in this workspace yet.";
pub const SOURCES_LOADING: &str = "Loading…";
pub const INTRO_HINT: &str =
    "What you add goes to the agent with your first message, as background.";
pub const ATTACH_FAILED: &str = "That could not be added";
pub const UNTITLED_SUMMARY: &str = "Summary";

/// What a screen reader calls the menu under a finished turn, and its button.
pub const MESSAGE_ACTIONS: &str = "Message actions";
pub const COPY_MESSAGE: &str = "Copy last message";
pub const MESSAGE_COPIED: &str = "Message copied";
pub const FORK_CHAT: &str = "Fork to new chat";
pub const FORK_WORKSPACE: &str = "Fork to new workspace";
pub const FORKED: &str = "Forked to a new chat";
pub const FORK_FAILED: &str = "The chat could not be forked";

/// What a screen reader says for how long a turn took.
#[must_use]
pub fn took(duration: &str) -> String {
    format!("Took {duration}")
}

/// What a screen reader says for a turn there is more to say about.
#[must_use]
pub fn took_with(duration: &str, details: &str) -> String {
    format!("Took {duration}. {details}")
}

/// When a turn ran and on which model: `Today at 3:40 PM to 3:41 PM · Claude
/// Opus 5`.
#[must_use]
pub fn turn_details(period: &str, model: Option<&str>) -> String {
    let mut letters = period.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    let period: String = first.into_iter().chain(letters).collect();
    match model {
        Some(model) => format!("{period} · {model}"),
        None => period,
    }
}

/// What a tab says a chat is called.
#[must_use]
pub fn close_label(chat: &str) -> String {
    format!("Close {chat}")
}

/// A subagent's tab: what it was asked to do.
#[must_use]
pub fn subagent_tab_label(task: &str) -> String {
    format!("Subagent {task}")
}

/// The words for a tab's mark, or `None` when it has none.
#[must_use]
pub const fn mark(mark: TabMark) -> Option<&'static str> {
    match mark {
        TabMark::None => None,
        TabMark::Working => Some("Working"),
        TabMark::NeedsInput => Some("Needs your answer"),
        TabMark::Stopped(cause) => Some(match cause {
            TurnStopCause::UsageLimit => "Usage limit reached",
            TurnStopCause::SpendCap => "Out of credits",
            TurnStopCause::SignIn => "Signed out",
            TurnStopCause::RateLimit => "Too many requests",
            TurnStopCause::Interrupted => "Cut off",
            TurnStopCause::Unclear => "Stopped",
        }),
        TabMark::Finished => Some("Finished"),
    }
}

/// How many messages wait to be sent once the agent is free.
#[must_use]
pub fn queued(n: usize) -> String {
    format!("{n} queued")
}

/// A chat with a message that was typed and not sent.
pub const UNSENT: &str = "Unsent message";

/// What a screen reader says for a tab: its name, then what stands out.
#[must_use]
pub fn tab_label(chat: &str, state: TabMark, queue: usize, unsent: bool) -> String {
    let mut label = chat.to_owned();
    if let Some(words) = mark(state) {
        label.push_str(", ");
        label.push_str(&words.to_lowercase());
    }
    if queue > 0 {
        label.push_str(", ");
        label.push_str(&queued(queue));
    }
    if unsent {
        label.push_str(", ");
        label.push_str(&UNSENT.to_lowercase());
    }
    label
}

/// Resting on a tab: the whole name, who runs the chat, and how it stands.
#[must_use]
pub fn tab_help(chat: &str, agent: &str, state: TabMark, unsent: bool) -> String {
    let standing = mark(state).into_iter().chain(unsent.then_some(UNSENT));
    let parts: Vec<&str> = [chat, agent].into_iter().chain(standing).collect();
    parts.join(" · ")
}

/// The file tab: the file's name, and where it is.
#[must_use]
pub fn file_tab_label(name: &str) -> String {
    format!("File {name}")
}

/// One closed chat in the menu. `closed` is how long ago, already in words.
#[must_use]
pub fn closed_row(chat: &str, agent: &str, closed: Option<&str>) -> String {
    match closed {
        Some(closed) => format!("{chat} · {agent} · closed {}", closed.to_lowercase()),
        None => format!("{chat} · {agent}"),
    }
}

#[must_use]
pub fn reopen_failed(chat: &str) -> String {
    format!("{chat} could not be reopened")
}

/// The heading of a new chat's first screen.
#[must_use]
pub fn intro_title(branch: &str) -> String {
    format!("New chat in {branch}")
}

#[must_use]
pub fn messages(n: usize) -> String {
    count(n, "message", "messages")
}

/// A chip for something that can be added, said aloud.
#[must_use]
pub fn chip_label(name: &str, detail: &str) -> String {
    if detail.is_empty() {
        name.to_owned()
    } else {
        format!("{name}, {detail}")
    }
}

/// Resting on a past chat's chip.
#[must_use]
pub fn chat_chip_help(agent: &str, updated: &str) -> String {
    format!("{agent} · {}", updated.to_lowercase())
}

#[must_use]
pub fn forked_into(workspace: &str) -> String {
    format!("Forked into the workspace {workspace}")
}
