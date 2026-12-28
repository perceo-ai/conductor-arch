//! The Changes panel of a workspace.

use archductor_core::archcar::protocol::WorkspaceChangeScope;

use crate::domain::changes::{ChangedFile, LineCounts, Staging};
use crate::domain::commits::{Commit, short_sha};
use crate::strings::count;

pub const TITLE: &str = "Changes";
pub const FILES: &str = "Changed files";
pub const SCOPE: &str = "Which changes to list";
pub const ALL: &str = "All changes";
pub const UNCOMMITTED: &str = "Uncommitted changes";
pub const RECENT_COMMITS: &str = "Recent commits";
pub const OPEN_COMMIT: &str = "Open the whole commit";

pub const LOADING: &str = "Loading changes…";
pub const NONE_ON_BRANCH: &str = "No changes on this branch yet";
pub const NONE_UNCOMMITTED: &str = "Nothing uncommitted";
pub const NONE_IN_COMMIT: &str = "This commit changed no files";
pub const FAILED: &str = "Couldn't load the changes";

pub const FILTER: &str = "Filter files by path";
pub const CLEAR_FILTER: &str = "Clear the filter";
pub const NO_MATCH: &str = "No changed file has that in its path";
pub const VIEWED: &str = "Viewed";
pub const VIEWED_HELP: &str = "Mark this file as viewed until it changes again";
pub const NOT_MARKED: &str = "The file could not be marked";

pub const BINARY: &str = "Binary";
pub const UNTRACKED: &str = "Untracked";
pub const STAGED: &str = "Staged";
pub const PARTLY_STAGED: &str = "Partly staged";

/// The one name for a scope: in the picker, on a file's diff, anywhere.
#[must_use]
pub fn scope(scope: &WorkspaceChangeScope) -> String {
    match scope {
        WorkspaceChangeScope::All => ALL.to_owned(),
        WorkspaceChangeScope::Uncommitted => UNCOMMITTED.to_owned(),
        WorkspaceChangeScope::Commit { sha } => commit(sha),
    }
}

/// `Commit c7fec7f`.
#[must_use]
pub fn commit(sha: &str) -> String {
    format!("Commit {}", short_sha(sha))
}

/// A commit in the scope picker: `c7fec7f Add jitter to retry backoff`.
#[must_use]
pub fn commit_option(commit: &Commit) -> String {
    format!("{} {}", commit.short_sha(), commit.subject)
        .trim()
        .to_owned()
}

/// What the list says when the scope has no files.
#[must_use]
pub const fn none(scope: &WorkspaceChangeScope) -> &'static str {
    match scope {
        WorkspaceChangeScope::All => NONE_ON_BRANCH,
        WorkspaceChangeScope::Uncommitted => NONE_UNCOMMITTED,
        WorkspaceChangeScope::Commit { .. } => NONE_IN_COMMIT,
    }
}

/// The label on a file that is not simply modified, if it needs one.
#[must_use]
pub const fn staging(staging: Staging) -> Option<&'static str> {
    match staging {
        Staging::Plain => None,
        Staging::Untracked => Some(UNTRACKED),
        Staging::Staged => Some(STAGED),
        Staging::PartlyStaged => Some(PARTLY_STAGED),
    }
}

/// Lines added to a file: `+3`.
#[must_use]
pub fn added(lines: usize) -> String {
    format!("+{lines}")
}

/// Lines removed from a file: `−1`.
#[must_use]
pub fn removed(lines: usize) -> String {
    format!("\u{2212}{lines}")
}

/// Everything a row says, as one sentence for screen readers and the
/// tooltip: `src/lib.rs, 3 added, 1 removed, untracked`.
#[must_use]
pub fn file_summary(file: &ChangedFile) -> String {
    let counts = match file.counts {
        LineCounts::Text { added, removed } => super::diff::line_counts(added, removed),
        LineCounts::Binary => BINARY.to_lowercase(),
    };
    let staging = staging(file.staging);
    let viewed = file.viewed.then_some(VIEWED);
    staging
        .into_iter()
        .chain(viewed)
        .fold(format!("{}, {counts}", file.path), |said, label| {
            format!("{said}, {}", label.to_lowercase())
        })
}

/// The count beside the title: `4 files`.
#[must_use]
pub fn file_count(files: usize) -> String {
    count(files, "file", "files")
}

/// The count beside the title once a file is viewed: `2 of 5 viewed`.
#[must_use]
pub fn viewed_count(viewed: usize, files: usize) -> String {
    format!("{viewed} of {files} viewed")
}

/// The button to the next comment: `Next comment, 3 open`.
#[must_use]
pub fn next_comment(open: usize) -> String {
    format!("Next comment, {open} open")
}
