//! The Summary panel.

use super::count;

pub const NO_SUMMARY: &str = "No summary yet";
pub const NO_SUMMARY_DETAIL: &str = "It appears once an agent has something to record.";
pub const BY_AGENT: &str = "Written by an agent";
pub const BY_PERSON: &str = "Edited by a person";
pub const BY_DRAFT: &str = "First draft";
pub const UPDATED: &str = "Updated";
pub const REFRESH: &str = "Refresh summary";
pub const EDIT: &str = "Edit summary";
pub const STOP_EDITING: &str = "Stop editing";
pub const REFRESHING: &str = "Refreshing…";
pub const UP_TO_DATE: &str = "Already up to date.";
pub const REFRESHED: &str = "The summary was refreshed.";

pub const EDITOR: &str = "Summary text";
pub const EDITOR_PLACEHOLDER: &str = "What is going on here, for whoever works on this next: the \
     goal, where it stands, decisions made, what is next, open questions.";
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving…";
pub const SAVED: &str = "Saved.";
pub const DRAFT: &str = "Draft for me";
pub const DRAFTING: &str = "Drafting…";
pub const DRAFT_READY: &str = "A draft is ready. Read it over, then save.";
pub const NOTHING_TO_SAVE: &str = "Write something before saving.";

pub const CURRENT_CHAT: &str = "Current chat";
pub const NO_CHAT: &str = "Open a chat to see what it is keeping track of.";
pub const NO_CHAT_CONTEXT: &str =
    "Nothing is kept for this chat yet. It appears after the next turn.";

pub const WORK: &str = "Open work";
pub const NO_WORK: &str = "No work is being tracked on this branch.";
pub const STATUS: &str = "Status";
pub const TO_DO: &str = "To do";
pub const IN_PROGRESS: &str = "In progress";
pub const BLOCKED: &str = "Blocked";
pub const REVIEW: &str = "In review";
pub const DONE: &str = "Done";
pub const FROM_CHAT: &str = "From a chat";
pub const UPDATING: &str = "Updating…";

pub const BLOCKED_TITLE: &str = "Why is this blocked?";
pub const BLOCKED_REASON: &str = "Reason";
pub const BLOCKED_CONFIRM: &str = "Mark as blocked";

pub const OVERLAPS: &str = "Agent sessions working on the same files";

/// What a screen reader calls one task's status control.
#[must_use]
pub fn status_of(title: &str) -> String {
    format!("Status of {title}")
}

#[must_use]
pub fn blocked_because(reason: &str) -> String {
    format!("Blocked: {reason}")
}

#[must_use]
pub fn overlap(session: &str, other: &str) -> String {
    format!("{session} and {other}")
}

#[must_use]
pub fn shared_files(files: usize) -> String {
    count(files, "shared file", "shared files")
}

#[must_use]
pub fn not_refreshed(reason: &str) -> String {
    format!("The summary was not refreshed. {reason}")
}

#[must_use]
pub fn not_drafted(reason: &str) -> String {
    format!("A draft could not be written. {reason}")
}

#[must_use]
pub fn not_saved(reason: &str) -> String {
    format!("The summary was not saved. {reason}")
}

#[must_use]
pub fn not_updated(reason: &str) -> String {
    format!("The task was not changed. {reason}")
}

/// The parts of the code a task covers, as a list in a sentence.
#[must_use]
pub fn areas(areas: &[String]) -> String {
    areas.join(", ")
}

/// Several facts about one piece of work, on one line.
#[must_use]
pub fn facts(facts: &[String]) -> String {
    facts.join(" · ")
}
