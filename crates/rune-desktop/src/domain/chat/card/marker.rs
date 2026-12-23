//! `{file.ext}` markers in a sent message.
//!
//! The composer writes a file chip into the message as its file name in
//! braces, and nothing else. This is the one scanner for that grammar;
//! Electron has two that disagree. CLEANUP.md §5 asks for messages to carry
//! structured attachment references instead.

use std::ops::Range;

/// Extensions that make `{name.ext}` a file and not prose in braces.
const EXTENSIONS: [&str; 29] = [
    "c", "cc", "cpp", "css", "gif", "go", "h", "hpp", "html", "jpeg", "jpg", "js", "jsx", "json",
    "md", "pdf", "png", "py", "rs", "scss", "sh", "sql", "toml", "ts", "tsx", "txt", "webp", "yml",
    "yaml",
];

/// The stamp core puts on a saved attachment's name: `-` and eight hex
/// digits before the extension.
const STAMP_DIGITS: usize = 8;
const ATTACHMENT_EXTENSION_MAX: usize = 16;

/// Where a marker's file is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// Saved with the chat, under its attachment folder.
    Attachment,
    /// Somewhere in the workspace, to be found by name.
    Workspace,
}

/// One marker found in a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// The bytes of the marker, braces included.
    pub range: Range<usize>,
    /// The file name between the braces.
    pub name: String,
    pub source: Source,
}

/// Every marker in `text`, in order.
#[must_use]
pub fn find(text: &str) -> Vec<Marker> {
    let mut markers = Vec::new();
    let mut from = 0;
    while let Some(open) = text.get(from..).and_then(|rest| rest.find('{')) {
        let start = from + open;
        let inner_start = start + 1;
        let Some(length) = text
            .get(inner_start..)
            .and_then(|rest| rest.find(['}', '{', '\n']))
        else {
            break;
        };
        let end = inner_start + length;
        let name = text.get(inner_start..end).unwrap_or_default();
        let closed = text.get(end..).is_some_and(|rest| rest.starts_with('}'));
        match source(name).filter(|_| closed) {
            Some(source) => {
                markers.push(Marker {
                    range: start..end + 1,
                    name: name.to_owned(),
                    source,
                });
                from = end + 1;
            }
            None => from = inner_start,
        }
    }
    markers
}

/// Whether `name` is a file name a marker may carry, and which kind.
#[must_use]
pub fn source(name: &str) -> Option<Source> {
    if is_attachment(name) {
        Some(Source::Attachment)
    } else if is_known_file(name) {
        Some(Source::Workspace)
    } else {
        None
    }
}

/// The path of a saved attachment, relative to the workspace.
#[must_use]
pub fn attachment_path(thread_id: i64, name: &str) -> String {
    format!(".context/archductor/{thread_id}/{name}")
}

/// `<kebab-case>-<8 hex>.<extension>`: the shape core gives a saved
/// attachment, specific enough to accept with any extension.
fn is_attachment(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let Some((label, stamp)) = stem.rsplit_once('-') else {
        return false;
    };
    let lower = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let label_ok = !label.is_empty()
        && label
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(lower));
    let stamp_ok = stamp.len() == STAMP_DIGITS
        && stamp
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    let extension_ok = (1..=ATTACHMENT_EXTENSION_MAX).contains(&extension.len())
        && extension
            .chars()
            .all(|c| lower(c) || matches!(c, '+' | '-'));
    label_ok && stamp_ok && extension_ok
}

fn is_known_file(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '+' | ' ' | '-'))
        && EXTENSIONS.contains(&extension)
}
