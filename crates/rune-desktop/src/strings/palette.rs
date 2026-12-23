//! The command palette.

pub const TITLE: &str = "Command palette";
pub const PLACEHOLDER: &str = "Search commands, workspaces and files";
pub const INPUT_LABEL: &str = "Search commands, workspaces and files";
pub const RESULTS: &str = "Results";
pub const NO_MATCHES: &str = "No matches";
/// What a file's row says it is.
pub const FILE: &str = "File";
/// What an Archductor's row says it is.
pub const ARCHDUCTOR: &str = "Archductor";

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
