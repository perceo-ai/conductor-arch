//! A diff as the daemon sends it, read once into typed values.
//!
//! The daemon answers with text: a unified patch, sometimes wrapped in a
//! commit header (`git show`) and sometimes followed by a notice that it cut
//! the patch short. This module separates the three, so no view looks for
//! prose inside a diff. The patch itself is read by rune-kit's parser.
//!
//! The notice is prose because the protocol has no flag for it; see
//! `docs/rune/CLEANUP.md`, "Prose and display text used as data".

mod commit_header;
mod copy;
#[cfg(test)]
mod tests;

use rune_kit::diff::FileDiff;

pub use commit_header::CommitHeader;
pub use copy::signed_text;

/// What starts every file in `git diff` output.
const FILE_START: &str = "diff --git ";
const TRUNCATION_START: &str = "[Diff truncated after ";
const TRUNCATION_END: &str = " bytes. Open the file for full context.]";

/// The daemon stopped the diff at a size limit; the rest was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Truncation {
    pub limit_bytes: u64,
}

/// One answer to a diff request.
#[derive(Debug, Clone, Default)]
pub struct Patch {
    /// The commit the patch belongs to, when the daemon sent `git show`.
    pub commit: Option<CommitHeader>,
    /// Lines before the first file that are not a commit header. Nothing the
    /// daemon sends today lands here; it is kept so nothing is dropped unseen.
    pub notes: Vec<String>,
    pub files: Vec<FileDiff>,
    pub truncated: Option<Truncation>,
}

impl Patch {
    /// Read a daemon diff answer.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let (body, truncated) = split_truncation(text);
        let (preamble, patch) = split_preamble(body);
        let commit = CommitHeader::parse(preamble);
        let notes = if commit.is_some() {
            Vec::new()
        } else {
            preamble
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        };
        Self {
            commit,
            notes,
            files: rune_kit::diff::parse(patch),
            truncated,
        }
    }

    /// Nothing to show: no file, no commit, no notice.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
            && self.commit.is_none()
            && self.notes.is_empty()
            && self.truncated.is_none()
    }

    /// Lines added and removed across every file.
    #[must_use]
    pub fn totals(&self) -> (usize, usize) {
        self.files.iter().fold((0, 0), |(added, removed), file| {
            (added + file.additions(), removed + file.deletions())
        })
    }
}

/// Cut the daemon's truncation notice off the end, if it is there.
fn split_truncation(text: &str) -> (&str, Option<Truncation>) {
    let trimmed = text.trim_end();
    let (body, last) = match trimmed.rsplit_once('\n') {
        Some((body, last)) => (body, last),
        None => ("", trimmed),
    };
    match truncation_notice(last) {
        Some(truncation) => (body, Some(truncation)),
        None => (text, None),
    }
}

fn truncation_notice(line: &str) -> Option<Truncation> {
    let limit_bytes = line
        .strip_prefix(TRUNCATION_START)?
        .strip_suffix(TRUNCATION_END)?
        .parse()
        .ok()?;
    Some(Truncation { limit_bytes })
}

/// Split the text before the first file from the patch. A patch with no
/// `diff --git` line (plain `diff -u`) has no preamble.
fn split_preamble(text: &str) -> (&str, &str) {
    if text.starts_with(FILE_START) {
        return ("", text);
    }
    let marker = format!("\n{FILE_START}");
    match text.find(&marker) {
        Some(at) => text.split_at(at + 1),
        None if CommitHeader::parse(text).is_some() => (text, ""),
        None => ("", text),
    }
}
