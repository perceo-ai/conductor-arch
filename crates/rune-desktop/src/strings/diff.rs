//! The diff view, wherever it is shown.

use crate::strings::count;

/// The whole diff, as a keyboard stop.
pub const VIEW: &str = "Diff";
pub const LIST: &str = "Changed lines by file";
pub const NO_NEWLINE: &str = "No newline at end of file";
pub const EXPAND_FILE: &str = "Show this file's changes";
pub const COLLAPSE_FILE: &str = "Hide this file's changes";
pub const COMMENT_LINE: &str = "Comment on this line";

pub const ADDED: &str = "Added";
pub const DELETED: &str = "Deleted";
pub const RENAMED: &str = "Renamed";
pub const COPIED: &str = "Copied";
pub const MODIFIED: &str = "Modified";

pub const BINARY_FILE: &str = "Binary file, not shown";
pub const MOVED_UNCHANGED: &str = "Moved without changes";
pub const MODE_CHANGED: &str = "Only the file's permissions changed";
pub const EMPTY_FILE: &str = "Empty file";
pub const NO_LINES_CHANGED: &str = "No lines changed";

pub const COPY_LINES: &str = "Copy lines";
pub const COPY_LINES_HELP: &str = "Copy the selected lines with their + and \u{2212} signs";
pub const CLEAR_SELECTION: &str = "Clear selection";

/// What a screen reader says for one line, so added and removed lines
/// are told apart without colour.
#[must_use]
pub fn added_line(number: u32, text: &str) -> String {
    format!("Added, line {number}: {text}")
}

#[must_use]
pub fn removed_line(number: u32, text: &str) -> String {
    format!("Removed, line {number}: {text}")
}

#[must_use]
pub fn unchanged_line(number: u32, text: &str) -> String {
    format!("Unchanged, line {number}: {text}")
}

/// `3 added, 1 removed`.
#[must_use]
pub fn line_counts(added: usize, removed: usize) -> String {
    format!("{added} added, {removed} removed")
}

/// A file header, read aloud.
#[must_use]
pub fn file_summary(
    path: &str,
    renamed_from: Option<&str>,
    added: usize,
    removed: usize,
) -> String {
    let counts = line_counts(added, removed);
    match renamed_from {
        Some(old) => format!("{path}, renamed from {old}, {counts}"),
        None => format!("{path}, {counts}"),
    }
}

#[must_use]
pub fn unchanged_lines(lines: u32) -> String {
    count(lines as usize, "unchanged line", "unchanged lines")
}

#[must_use]
pub fn unchanged_lines_before(lines: u32, hunk: &str) -> String {
    format!("{}, then {hunk}", unchanged_lines(lines))
}

#[must_use]
pub fn show_hidden_lines(lines: u32) -> String {
    format!(
        "Show {}",
        count(lines as usize, "hidden line", "hidden lines")
    )
}

#[must_use]
pub fn show_more_above(lines: u32) -> String {
    format!(
        "Show {} above",
        count(lines as usize, "more line", "more lines")
    )
}

#[must_use]
pub fn show_more_below(lines: u32) -> String {
    format!(
        "Show {} below",
        count(lines as usize, "more line", "more lines")
    )
}

#[must_use]
pub fn show_all_lines(lines: u32) -> String {
    // Starts with the words on the button, so asking for it by what
    // it shows finds it.
    format!("{}, show all", unchanged_lines(lines))
}

#[must_use]
pub fn lines_selected(lines: usize) -> String {
    count(lines, "line selected", "lines selected")
}

/// Shown above a diff the background service cut short.
#[must_use]
pub fn truncated(limit_bytes: u64) -> String {
    format!(
        "This diff is too large to show in full. Only the first {} is here; open the file to see the rest.",
        bytes(limit_bytes)
    )
}

/// Who made a commit and when: `Ada Example · Tue Dec 1 10:00:00 2026`.
#[must_use]
pub fn commit_byline(author: &str, date: &str) -> String {
    match (author.is_empty(), date.is_empty()) {
        (false, false) => format!("{author} \u{b7} {date}"),
        (false, true) => author.to_owned(),
        (true, _) => date.to_owned(),
    }
}

/// A size in the largest unit that keeps it a small number: `200 KB`.
#[must_use]
pub fn bytes(bytes: u64) -> String {
    const KB: u64 = 1000;
    const MB: u64 = KB * 1000;
    if bytes >= MB {
        format!("{} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{} KB", bytes / KB)
    } else {
        count(
            usize::try_from(bytes).unwrap_or(usize::MAX),
            "byte",
            "bytes",
        )
    }
}
