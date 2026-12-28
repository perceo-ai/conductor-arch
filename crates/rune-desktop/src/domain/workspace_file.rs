//! Reading and commenting on a workspace's files: the daemon's free strings,
//! typed.
//!
//! Two things arrive as prose. Why a file cannot be opened is an error
//! message ("binary file cannot be edited: x"), and a review comment's state
//! is a string. Both are decoded here, once, so no view reads the wording.
//! See `docs/rune/CLEANUP.md`, "Files (found in WP-16)".

use archductor_core::workspace::ReviewComment;

use crate::daemon::DaemonError;

/// A file this size or larger opens read-only. The editor keeps its whole
/// text in one string and its undo history is bounded at this size, so
/// editing past it would cost more than it gives. The daemon refuses to
/// read anything over its own limit long before memory is a concern.
pub const READ_ONLY_FROM_BYTES: usize = 1024 * 1024;

/// Why the daemon would not hand over a file's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRefusal {
    /// Over the daemon's size limit. Holds the file's size in bytes when
    /// the daemon said.
    TooLarge(Option<u64>),
    /// Not text.
    Binary,
    /// Text, but not UTF-8.
    NotUtf8,
    /// A folder, or nothing at all: it was deleted or moved.
    NotAFile,
    /// The path points outside the workspace.
    OutsideWorkspace,
    /// Anything else, with the reason as it was given.
    Other(String),
}

impl FileRefusal {
    /// The daemon reports these only as text. This is the one place that
    /// text is read; `tests` pins the wording to the daemon's.
    #[must_use]
    pub fn from_error(error: &DaemonError) -> Self {
        let DaemonError::Refused(message) = error else {
            return Self::Other(error.to_string());
        };
        if let Some(rest) = message.strip_prefix("file too large to edit") {
            let bytes = rest
                .trim()
                .trim_start_matches('(')
                .split_whitespace()
                .next()
                .and_then(|number| number.parse().ok());
            Self::TooLarge(bytes)
        } else if message.starts_with("binary file cannot be edited") {
            Self::Binary
        } else if message.starts_with("file is not valid UTF-8") {
            Self::NotUtf8
        } else if message.starts_with("not a file") {
            Self::NotAFile
        } else if message.starts_with("path escapes workspace") {
            Self::OutsideWorkspace
        } else {
            Self::Other(message.clone())
        }
    }

    /// Whether the file may simply be gone, so saving would create it
    /// rather than overwrite someone's work.
    #[must_use]
    pub const fn is_missing(&self) -> bool {
        matches!(self, Self::NotAFile)
    }
}

/// Whether a review comment still needs an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentState {
    Open,
    Resolved,
    /// A state this build does not know. Shown without a claim either way.
    Other,
}

impl CommentState {
    #[must_use]
    pub fn parse(status: &str) -> Self {
        match status {
            "open" => Self::Open,
            "resolved" => Self::Resolved,
            _ => Self::Other,
        }
    }
}

/// One review comment on a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileComment {
    pub id: i64,
    /// The line it is about; `None` for the file as a whole.
    pub line: Option<u32>,
    /// The last line, when it is about more than one.
    pub end: Option<u32>,
    pub body: String,
    pub state: CommentState,
}

impl FileComment {
    #[must_use]
    pub fn from_record(record: &ReviewComment) -> Self {
        let number = |line: Option<i64>| {
            line.and_then(|line| u32::try_from(line).ok())
                .filter(|line| *line > 0)
        };
        let line = number(record.line_number);
        Self {
            id: record.id,
            line,
            end: number(record.end_line).filter(|end| Some(*end) > line),
            body: record.body.clone(),
            state: CommentState::parse(&record.status),
        }
    }
}

/// The comments on `path` out of a workspace's whole list, file-level ones
/// first and then by line.
#[must_use]
pub fn comments_on(records: &[ReviewComment], path: &str) -> Vec<FileComment> {
    let mut comments: Vec<_> = records
        .iter()
        .filter(|record| record.file_path == path)
        .map(FileComment::from_record)
        .collect();
    comments.sort_by_key(|comment| (comment.line, comment.id));
    comments
}

/// What someone typed in the line box of the comment form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEntry {
    /// Left empty: the comment is about the whole file.
    WholeFile,
    Line(u32),
    /// The first and the last of several lines.
    Lines(u32, u32),
    /// Not a line number.
    Invalid,
}

impl LineEntry {
    #[must_use]
    pub fn parse(typed: &str) -> Self {
        let typed = typed.trim();
        if typed.is_empty() {
            return Self::WholeFile;
        }
        let number = |typed: &str| typed.trim().parse::<u32>().ok().filter(|line| *line > 0);
        let (first, last) = typed
            .split_once(['-', '\u{2013}'])
            .unwrap_or((typed, typed));
        match (number(first), number(last)) {
            (Some(first), Some(last)) if first == last => Self::Line(first),
            (Some(first), Some(last)) if first < last => Self::Lines(first, last),
            _ => Self::Invalid,
        }
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::workspace::ReviewComment;

    use super::{CommentState, FileRefusal, LineEntry, comments_on};
    use crate::daemon::DaemonError;

    fn refused(message: &str) -> FileRefusal {
        FileRefusal::from_error(&DaemonError::Refused(message.to_owned()))
    }

    /// The messages are `crates/core/src/workspace.rs`'s, word for word.
    #[test]
    fn the_daemons_refusals_are_told_apart() {
        assert_eq!(
            refused("file too large to edit (3145728 bytes)"),
            FileRefusal::TooLarge(Some(3_145_728))
        );
        assert_eq!(
            refused("file too large to edit"),
            FileRefusal::TooLarge(None)
        );
        assert_eq!(
            refused("binary file cannot be edited: assets/logo.png"),
            FileRefusal::Binary
        );
        assert_eq!(
            refused("file is not valid UTF-8: notes/latin1.txt"),
            FileRefusal::NotUtf8
        );
        assert_eq!(refused("not a file: src"), FileRefusal::NotAFile);
        assert_eq!(
            refused("path escapes workspace: ../secrets"),
            FileRefusal::OutsideWorkspace
        );
        assert_eq!(
            refused("workspace not found"),
            FileRefusal::Other("workspace not found".to_owned())
        );
    }

    #[test]
    fn a_failure_that_is_not_a_refusal_keeps_its_own_sentence() {
        let refusal = FileRefusal::from_error(&DaemonError::TimedOut);
        assert_eq!(
            refusal,
            FileRefusal::Other(DaemonError::TimedOut.to_string())
        );
        assert!(!refusal.is_missing());
        assert!(refused("not a file: gone.rs").is_missing());
    }

    fn record(id: i64, path: &str, line: Option<i64>, status: &str) -> ReviewComment {
        ReviewComment {
            id,
            workspace_id: 1,
            file_path: path.to_owned(),
            line_number: line,
            end_line: None,
            body: format!("comment {id}"),
            status: status.to_owned(),
            github_thread_id: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn comments_are_filtered_to_the_file_and_ordered_by_line() {
        let records = [
            record(1, "a.rs", Some(40), "open"),
            record(2, "b.rs", Some(1), "open"),
            record(3, "a.rs", None, "resolved"),
            record(4, "a.rs", Some(7), "wontfix"),
            record(5, "a.rs", Some(0), "open"),
        ];
        let comments = comments_on(&records, "a.rs");
        let order: Vec<_> = comments
            .iter()
            .map(|comment| (comment.id, comment.line))
            .collect();
        assert_eq!(
            order,
            [(3, None), (5, None), (4, Some(7)), (1, Some(40))],
            "line 0 is no line"
        );
        assert_eq!(comments[0].state, CommentState::Resolved);
        assert_eq!(comments[2].state, CommentState::Other);
        assert_eq!(comments[3].state, CommentState::Open);
    }

    #[test]
    fn the_line_box_takes_a_positive_number_or_nothing() {
        assert_eq!(LineEntry::parse(""), LineEntry::WholeFile);
        assert_eq!(LineEntry::parse("  "), LineEntry::WholeFile);
        assert_eq!(LineEntry::parse(" 12 "), LineEntry::Line(12));
        assert_eq!(LineEntry::parse("3-7"), LineEntry::Lines(3, 7));
        assert_eq!(LineEntry::parse("3 \u{2013} 7"), LineEntry::Lines(3, 7));
        assert_eq!(LineEntry::parse("3-3"), LineEntry::Line(3));
        for typed in [
            "0", "-3", "7-3", "3-", "0-3", "1-2-3", "1.5", "twelve", "12a",
        ] {
            assert_eq!(LineEntry::parse(typed), LineEntry::Invalid, "{typed}");
        }
    }
}
