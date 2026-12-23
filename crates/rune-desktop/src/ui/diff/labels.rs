//! The diff view's words, from the strings module.

use rune_kit::diff::{DiffLabel, FileStatus, LineKind};

use crate::strings::diff as copy;

/// Our text for everything the kit's diff names. `None` keeps the kit's
/// own, which only happens for a label a newer kit adds.
pub(super) fn label(label: DiffLabel<'_>) -> Option<String> {
    let text = match label {
        DiffLabel::List => copy::LIST.to_owned(),
        DiffLabel::Line { kind, number, text } => match kind {
            LineKind::Added => copy::added_line(number, text),
            LineKind::Removed => copy::removed_line(number, text),
            LineKind::Context => copy::unchanged_line(number, text),
        },
        DiffLabel::CommentLine => copy::COMMENT_LINE.to_owned(),
        DiffLabel::NoNewlineAtEndOfFile => copy::NO_NEWLINE.to_owned(),
        DiffLabel::UnchangedLines(lines) | DiffLabel::UnmodifiedLines(lines) => {
            copy::unchanged_lines(lines)
        }
        DiffLabel::UnchangedLinesBefore { count, header } => {
            copy::unchanged_lines_before(count, header)
        }
        DiffLabel::ShowHiddenLines(lines) => copy::show_hidden_lines(lines),
        DiffLabel::ShowMoreLinesAbove(lines) => copy::show_more_above(lines),
        DiffLabel::ShowMoreLinesBelow(lines) => copy::show_more_below(lines),
        DiffLabel::ShowAllLines(lines) => copy::show_all_lines(lines),
        DiffLabel::ExpandFile => copy::EXPAND_FILE.to_owned(),
        DiffLabel::CollapseFile => copy::COLLAPSE_FILE.to_owned(),
        DiffLabel::FileStatus(status) => match status {
            FileStatus::Added => copy::ADDED,
            FileStatus::Deleted => copy::DELETED,
            FileStatus::Renamed => copy::RENAMED,
            FileStatus::Copied => copy::COPIED,
            FileStatus::Modified => copy::MODIFIED,
        }
        .to_owned(),
        DiffLabel::FileSummary {
            path,
            renamed_from,
            additions,
            deletions,
        } => copy::file_summary(path, renamed_from, additions, deletions),
        DiffLabel::BinaryFile => copy::BINARY_FILE.to_owned(),
        DiffLabel::MovedWithoutChanges => copy::MOVED_UNCHANGED.to_owned(),
        DiffLabel::ModeChanged => copy::MODE_CHANGED.to_owned(),
        DiffLabel::EmptyFile => copy::EMPTY_FILE.to_owned(),
        DiffLabel::NoChanges => copy::NO_LINES_CHANGED.to_owned(),
        _ => return None,
    };
    Some(text)
}
