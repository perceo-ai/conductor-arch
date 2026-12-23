//! The Context panel.

pub const DETAIL: &str = "Notes and files kept with this branch for its agents to read. This is \
     not long-term memory.";
pub const KIND: &str = "Kind";
pub const NOTE: &str = "Note";
pub const FILE: &str = "File";
pub const SUMMARY: &str = "Summary";
pub const CONTEXT_PACK: &str = "Context pack";
pub const MEMORY: &str = "Memory";
pub const NEW: &str = "Note text or file path";
pub const PLACEHOLDER: &str = "Write a note, or the path of a file";
pub const ADD: &str = "Add";
pub const ADD_PINNED: &str = "Add pinned";
pub const ADDING: &str = "Adding…";
pub const REMOVING: &str = "Removing…";
pub const PINNED: &str = "Pinned";
pub const LIST: &str = "Context";
pub const EMPTY: &str = "No notes or files yet";
pub const EMPTY_DETAIL: &str = "Pin what every agent on this branch should know.";
pub const ADDED: &str = "Added.";
pub const REMOVED: &str = "Removed.";

pub const REMOVE_TITLE: &str = "Remove this from the context?";

/// What a screen reader says for one entry's remove button.
#[must_use]
pub fn remove(body: &str) -> String {
    format!("Remove: {body}")
}

#[must_use]
pub fn remove_detail(body: &str) -> String {
    format!("“{body}” will no longer be given to agents on this branch.")
}

#[must_use]
pub fn not_added(reason: &str) -> String {
    format!("This was not added. {reason}")
}

#[must_use]
pub fn not_removed(reason: &str) -> String {
    format!("This was not removed. {reason}")
}
