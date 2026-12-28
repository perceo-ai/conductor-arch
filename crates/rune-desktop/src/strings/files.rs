//! The Files panel, and the file tab with its Diff, Edit and Preview views.

use crate::domain::workspace_file::FileRefusal;

// The Files panel.
pub const PANEL: &str = "Files";
pub const LOADING: &str = "Loading files…";
pub const NO_FILES: &str = "No files";
pub const NO_FILES_DETAIL: &str = "This workspace has no files yet.";
/// Over a list the background service had to cut.
#[must_use]
pub fn first_files(count: usize) -> String {
    format!("This workspace has more files. Only the first {count} are listed.")
}
/// Under a search of a list the background service had to cut.
#[must_use]
pub fn first_searched(count: usize) -> String {
    format!("This workspace has more files. Only the first {count} are searched.")
}
pub const NOT_LISTED: &str = "The files could not be listed";
/// What a screen reader calls a row's context menu.
pub const OPEN_MENU: &str = "Open with";

// The file tab.
pub const TAB: &str = "File";
pub const NOTHING_OPEN: &str = "No file open";
pub const NOTHING_OPEN_DETAIL: &str =
    "Choose a file from the list to see its changes, edit it or preview it.";
pub const CLOSE: &str = "Close file";
/// The name of the Diff, Edit and Preview switch.
pub const MODES: &str = "File view";
pub const DIFF: &str = "Diff";
pub const EDIT: &str = "Edit";
pub const PREVIEW: &str = "Preview";
pub const UNSAVED: &str = "Unsaved changes";

// Diff.

// Edit.
pub const FILE_LOADING: &str = "Loading file…";
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving…";
pub const SAVED: &str = "Saved";
pub const PLAIN_TEXT: &str = "Plain text";
pub const READ_ONLY: &str = "Read-only";
pub const READ_ONLY_LARGE: &str = "This file is large, so it opens read-only.";
/// Said after the editor's name, and shown in the footer while it has focus.
pub const EDITOR_KEYS: &str = "Tab indents. Escape leaves the editor.";
pub const CHANGED_ON_DISK: &str = "This file changed on disk while you were editing it.";
pub const KEEP_MINE: &str = "Keep my changes";
pub const RELOAD: &str = "Reload from disk";
pub const RELOAD_TITLE: &str = "Reload from disk?";
pub const RELOAD_DETAIL: &str = "Your unsaved changes to this file will be discarded.";
pub const RELOAD_CONFIRM: &str = "Discard and reload";
pub const NOT_SAVED: &str = "The file was not saved";

// Preview.
pub const PREVIEW_LABEL: &str = "Preview";

// Review comments.
pub const COMMENTS: &str = "Review comments";
pub const COMMENTS_LOADING: &str = "Loading comments…";
pub const COMMENTS_NOT_LOADED: &str = "The comments could not be loaded";
pub const NO_COMMENTS: &str = "No comments on this file yet";
pub const WHOLE_FILE: &str = "Whole file";
pub const COMMENT_OPEN: &str = "Open";
pub const COMMENT_RESOLVED: &str = "Resolved";
pub const LINE_LABEL: &str = "Line";
pub const BODY_LABEL: &str = "Comment";
pub const BODY_PLACEHOLDER: &str = "Add a comment on this file";
pub const ADD_COMMENT: &str = "Add comment";
pub const COMMENT_NEEDS_WORDS: &str = "Write a comment first";
pub const LINE_INVALID: &str =
    "Enter a line like 12 or lines like 12-15, or leave it empty to comment on the whole file.";
pub const COMMENT: &str = "Review comment";
pub const RESOLVE: &str = "Resolve";
pub const NOT_RESOLVED: &str = "The comment was not resolved";
pub const COMMENT_NOT_ADDED: &str = "The comment was not added";

/// What a screen reader calls the editor: "Edit src/main.rs".
#[must_use]
pub fn editor(path: &str) -> String {
    format!("Edit {path}")
}

/// Where a comment points: "Line 12".
#[must_use]
pub fn line(number: u32) -> String {
    format!("Line {number}")
}

/// Where a comment points: the whole file, "Line 12" or "Lines 12\u{2013}15".
#[must_use]
pub fn place(first: Option<u32>, last: Option<u32>) -> String {
    match (first, last) {
        (None, _) => WHOLE_FILE.to_owned(),
        (Some(first), None) => line(first),
        (Some(first), Some(last)) => format!("Lines {first}\u{2013}{last}"),
    }
}

/// Lines as someone would type them in the line box.
#[must_use]
pub fn entry(first: u32, last: u32) -> String {
    if first == last {
        first.to_string()
    } else {
        format!("{first}-{last}")
    }
}

/// The footer's status after a failed save.
#[must_use]
pub fn save_failed(reason: &str) -> String {
    format!("{NOT_SAVED}: {reason}")
}

/// A size for people: "2.5 GB", "3.0 MB", "640 KB".
#[must_use]
pub fn size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * KB;
    const GB: u64 = MB * KB;
    if bytes >= MB {
        // One decimal place, by integer arithmetic: no lossy casts.
        let (unit, name) = if bytes >= GB { (GB, "GB") } else { (MB, "MB") };
        let tenths = bytes.saturating_mul(10) / unit;
        format!("{}.{} {name}", tenths / 10, tenths % 10)
    } else if bytes >= KB {
        format!("{} KB", bytes / KB)
    } else {
        super::count(
            usize::try_from(bytes).unwrap_or(usize::MAX),
            "byte",
            "bytes",
        )
    }
}

/// The heading over a file that cannot be shown.
#[must_use]
pub const fn refusal_title(refusal: &FileRefusal) -> &'static str {
    match refusal {
        FileRefusal::TooLarge(_) => "This file is too large to open here",
        FileRefusal::Binary => "This file is not text",
        FileRefusal::NotUtf8 => "This file's text encoding is not supported",
        FileRefusal::NotAFile => "This file is no longer there",
        FileRefusal::OutsideWorkspace => "This path is outside the workspace",
        FileRefusal::Other(_) => "The file could not be opened",
    }
}

/// What happened and what to do next.
#[must_use]
pub fn refusal_detail(refusal: &FileRefusal) -> String {
    match refusal {
        FileRefusal::TooLarge(Some(bytes)) => format!(
            "It is {}, more than Archductor opens. Open it in an editor from the Files panel.",
            size(*bytes)
        ),
        FileRefusal::TooLarge(None) => {
            "It is more than Archductor opens. Open it in an editor from the Files panel."
                .to_owned()
        }
        FileRefusal::Binary => {
            "Archductor shows text files. Open this one in its own app from the Files panel."
                .to_owned()
        }
        FileRefusal::NotUtf8 => "Archductor reads UTF-8 text. Open this file in an editor that \
                                 reads its encoding, or convert it."
            .to_owned(),
        FileRefusal::NotAFile => {
            "It may have been moved or deleted. Choose another file in the Files panel.".to_owned()
        }
        FileRefusal::OutsideWorkspace => {
            "Archductor only opens files inside the workspace's folder.".to_owned()
        }
        FileRefusal::Other(reason) => reason.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::{refusal_detail, size};
    use crate::domain::workspace_file::FileRefusal;

    #[test]
    fn sizes_read_in_the_largest_unit_that_fits() {
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(900), "900 bytes");
        assert_eq!(size(640 * 1024), "640 KB");
        assert_eq!(size(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(size(2_621_440), "2.5 MB");
    }

    #[test]
    fn a_refusal_never_shows_the_daemons_wording() {
        let detail = refusal_detail(&FileRefusal::TooLarge(Some(3 * 1024 * 1024)));
        assert!(detail.starts_with("It is 3.0 MB"), "{detail}");
        assert!(!refusal_detail(&FileRefusal::Binary).contains("cannot be edited"));
    }
}
