//! A chat: the timeline of what was said and done.

use crate::domain::chat::{Generation, RowKind, Speaker};

/// What a screen reader calls the list of messages.
pub const LOG_LABEL: &str = "Chat messages";
pub const EMPTY_TITLE: &str = "No messages yet";
pub const EMPTY_DETAIL: &str = "Send a message to start the chat.";
pub const LOADING: &str = "Loading chat…";
pub const LOAD_FAILED_TITLE: &str = "This chat could not be loaded";
pub const RETRY: &str = "Try again";
/// The button that goes back to the newest message.
pub const TO_END: &str = "Go to the newest message";
pub const RAIL_LABEL: &str = "Your messages";
pub const RAIL_HELP: &str = "Use the arrow keys to move between your messages";
pub const EMPTY_MESSAGE: &str = "Empty message";
pub const SENDING: &str = "Sending…";
/// Of a message sent while the agent works, until it takes it in.
pub const UNREAD: &str = "Not read yet";

/// What a screen reader says for a message the agent has not read.
#[must_use]
pub fn unread_label(label: &str) -> String {
    format!("{label}. {UNREAD}")
}
pub const RUNNING: &str = "Running";
pub const FAILED: &str = "Failed";
pub const REASONING: &str = "Reasoning";

/// The line under the title when a chat could not be loaded.
#[must_use]
pub fn load_failed_detail(reason: &str) -> String {
    format!("{reason}. Check that Archductor's background service is running, then try again.")
}

/// The button that brings back rows older than the ones held.
#[must_use]
pub fn show_earlier(withheld: usize) -> String {
    format!("Show earlier messages ({})", grouped(withheld))
}

/// `12345` as `12,345`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// What the loader says, or `None` when nothing is coming.
#[must_use]
pub const fn generation(state: Generation, slow: bool) -> Option<&'static str> {
    match (state, slow) {
        (Generation::Idle, _) => None,
        (Generation::Generating, _) => Some("Generating"),
        (Generation::Starting, false) => Some("Starting"),
        (Generation::Starting, true) => Some("Still starting"),
    }
}

#[must_use]
pub const fn speaker(speaker: Speaker) -> &'static str {
    match speaker {
        Speaker::You => "You",
        Speaker::Agent => "Agent",
    }
}

/// The word in front of an event row's target: what the agent did.
#[must_use]
pub const fn verb(kind: RowKind) -> &'static str {
    match kind {
        RowKind::Command | RowKind::Process => "Ran",
        RowKind::Background => "Background",
        RowKind::Error => "Error",
        RowKind::Retry => "Retrying",
        RowKind::File => "Read",
        RowKind::Diff => "Edited",
        RowKind::HookFeedback => "Hook",
        RowKind::Subagent | RowKind::NestedTranscript => "Asked",
        _ => "Used",
    }
}

/// What a screen reader says for a row: who spoke, then how it starts.
#[must_use]
pub fn row_label(kind: RowKind, preview: &str) -> String {
    let who = speaker(kind.speaker());
    let preview = if preview.is_empty() {
        EMPTY_MESSAGE
    } else {
        preview
    };
    match kind {
        RowKind::User | RowKind::Assistant => format!("{who}: {preview}"),
        RowKind::Reasoning => format!("{who}, reasoning: {preview}"),
        kind => format!("{who}, {}: {preview}", verb(kind).to_lowercase()),
    }
}

/// One rail tick: where it is in the list and what it jumps to.
#[must_use]
pub fn rail_tick(index: usize, total: usize, preview: &str, merged: usize) -> String {
    let preview = if preview.is_empty() {
        EMPTY_MESSAGE
    } else {
        preview
    };
    let more = merged.saturating_sub(1);
    if more == 0 {
        format!("Message {} of {total}: {preview}", index + 1)
    } else {
        format!(
            "Message {} of {total}: {preview} (and {more} more nearby)",
            index + 1
        )
    }
}
