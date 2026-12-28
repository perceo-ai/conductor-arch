//! The command palette.

pub const TITLE: &str = "Command palette";
pub const PLACEHOLDER: &str = "Search commands, chats, workspaces and files";
pub const INPUT_LABEL: &str = "Search commands, chats, workspaces and files";
pub const RESULTS: &str = "Results";
pub const NO_MATCHES: &str = "No matches";
/// What a file's row says it is.
pub const FILE: &str = "File";
/// What an Archductor's row says it is.
pub const ARCHDUCTOR: &str = "Archductor";

/// What a settings page's row says it is.
pub const SETTINGS: &str = "Settings";

/// The hint of a workspace found by its pull request.
#[must_use]
pub fn pull_request(number: i64, repository: &str) -> String {
    format!("Pull request #{number} · {repository}")
}

/// The hint of something run from the palette earlier.
#[must_use]
pub fn recent(hint: &str) -> String {
    format!("Recent · {hint}")
}

/// What a screen reader says for a row: its name, then where it belongs.
#[must_use]
pub fn option(title: &str, hint: &str) -> String {
    format!("{title}, {hint}")
}
