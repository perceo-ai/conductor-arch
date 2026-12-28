//! Finding text in a workspace's files, at the top of the Files panel.

use archductor_core::text_search::TextSearchCut;

use crate::screens::workspace::search::Choice;

pub const TEXT: &str = "Search in files";
pub const FILES: &str = "Files to search";
pub const FILES_HINT: &str = "All files, or src/**/*.rs";
pub const RESULTS: &str = "Lines found";
pub const CLEAR: &str = "Clear search";
pub const SEARCHING: &str = "Searching\u{2026}";

#[must_use]
pub const fn choice(choice: Choice) -> &'static str {
    match choice {
        Choice::MatchCase => "Match case",
        Choice::WholeWord => "Whole word",
        Choice::Expression => "Expression",
    }
}

fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// How much was found.
#[must_use]
pub fn found(lines: usize, files: usize) -> String {
    if lines == 0 {
        return "Nothing found".to_owned();
    }
    format!(
        "{} in {}",
        counted(lines, "line", "lines"),
        counted(files, "file", "files")
    )
}

/// The service gives its reasons in lower case.
#[must_use]
pub fn failed(reason: &str) -> String {
    let mut letters = reason.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// Why there may be more than is listed. With lines listed, Return opens one.
#[must_use]
pub const fn cut(cut: TextSearchCut, listed: bool) -> &'static str {
    match cut {
        TextSearchCut::Lines => "There are more matches. Only the first ones are listed.",
        TextSearchCut::LinesInFile => "Some files have more matches than are listed.",
        TextSearchCut::LongLines => "Only the start of very long lines was searched.",
        TextSearchCut::Time => "The search took too long and stopped. There may be more matches.",
        TextSearchCut::Replaced if listed => {
            "A newer search stopped this one. Edit the text to search again."
        }
        TextSearchCut::Replaced => "A newer search stopped this one. Press Return to search again.",
    }
}

#[must_use]
pub fn skipped(files: u32) -> String {
    if files == 1 {
        "1 file was not searched: it is over 2 MB or not UTF-8 text.".to_owned()
    } else {
        format!("{files} files were not searched: over 2 MB or not UTF-8 text.")
    }
}

/// What a screen reader calls a file over its lines.
#[must_use]
pub fn file(path: &str, lines: usize) -> String {
    format!("{path}, {}", counted(lines, "line", "lines"))
}

/// What a screen reader calls a found line.
#[must_use]
pub fn line(number: u32, text: &str) -> String {
    format!("Line {number}: {text}")
}
