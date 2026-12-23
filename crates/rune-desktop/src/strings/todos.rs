//! The Todos panel.

pub const EMPTY: &str = "No todos yet";
pub const EMPTY_DETAIL: &str = "Write down what is left to do in this workspace.";
pub const NEW: &str = "New todo";
pub const PLACEHOLDER: &str = "What needs doing?";
pub const ADD: &str = "Add todo";
pub const ADDING: &str = "Adding…";
pub const LIST: &str = "Todos";
pub const OPEN: &str = "Open";
pub const DONE: &str = "Done";
pub const FROM_CHAT: &str = "From a chat";

/// What a screen reader says for one todo.
#[must_use]
pub fn row(status: &str, text: &str) -> String {
    format!("{status}: {text}")
}

#[must_use]
pub fn not_added(reason: &str) -> String {
    format!("The todo was not added. {reason}")
}
