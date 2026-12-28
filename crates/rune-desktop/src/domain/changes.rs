//! One changed file in a workspace, as the Changes panel lists it.

use archductor_core::workspace::DiffFileSummary;

/// How much of a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCounts {
    Text {
        added: usize,
        removed: usize,
    },
    /// Git does not count lines in a binary file.
    Binary,
}

/// Where an uncommitted change stands with git's index. Committed changes
/// are `Plain`, as are edits that are simply not staged: that is the usual
/// state and needs no label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Staging {
    #[default]
    Plain,
    /// A new file git is not tracking yet.
    Untracked,
    Staged,
    /// Some of the file's changes are staged and some are not.
    PartlyStaged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Path from the workspace root.
    pub path: String,
    pub counts: LineCounts,
    pub staging: Staging,
    /// Someone marked it as viewed, and it has not changed since.
    pub viewed: bool,
}

impl From<DiffFileSummary> for ChangedFile {
    fn from(summary: DiffFileSummary) -> Self {
        let counts = match (summary.additions, summary.deletions) {
            (Some(added), Some(removed)) => LineCounts::Text { added, removed },
            _ => LineCounts::Binary,
        };
        let staging = match (summary.untracked, summary.staged, summary.unstaged) {
            (true, _, _) => Staging::Untracked,
            (false, true, true) => Staging::PartlyStaged,
            (false, true, false) => Staging::Staged,
            (false, false, _) => Staging::Plain,
        };
        Self {
            path: summary.path,
            counts,
            staging,
            viewed: summary.viewed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ChangedFile, DiffFileSummary, LineCounts, Staging};

    fn summary(staged: bool, unstaged: bool, untracked: bool) -> DiffFileSummary {
        DiffFileSummary {
            path: "src/lib.rs".to_owned(),
            additions: Some(3),
            deletions: Some(1),
            staged,
            unstaged,
            untracked,
            viewed: false,
        }
    }

    #[test]
    fn staging_is_read_from_the_three_flags() {
        let staging = |staged, unstaged, untracked| {
            ChangedFile::from(summary(staged, unstaged, untracked)).staging
        };
        assert_eq!(staging(false, false, false), Staging::Plain);
        assert_eq!(staging(false, true, false), Staging::Plain);
        assert_eq!(staging(true, false, false), Staging::Staged);
        assert_eq!(staging(true, true, false), Staging::PartlyStaged);
        assert_eq!(staging(false, true, true), Staging::Untracked);
    }

    #[test]
    fn a_file_with_no_line_counts_is_binary() {
        let file = ChangedFile::from(DiffFileSummary {
            additions: None,
            deletions: None,
            ..summary(false, true, false)
        });
        assert_eq!(file.counts, LineCounts::Binary);
        assert_eq!(
            ChangedFile::from(summary(false, true, false)).counts,
            LineCounts::Text {
                added: 3,
                removed: 1
            }
        );
    }
}
