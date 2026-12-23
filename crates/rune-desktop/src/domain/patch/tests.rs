//! The parser against diffs recorded from git. `fixtures/` holds the bytes
//! exactly as `git diff` and `git show` wrote them; `truncated.diff` is one
//! cut short the way the daemon cuts it.

mod parity;

use rune_kit::diff::{FileStatus, LineKind, LineRef, Side};

use super::{CommitHeader, Patch, Truncation, signed_text};

const SMALL: &str = include_str!("fixtures/small.diff");
const NO_TRAILING_NEWLINE: &str = include_str!("fixtures/no_trailing_newline.diff");
const MIXED: &str = include_str!("fixtures/mixed.diff");
const COMMIT_SHOW: &str = include_str!("fixtures/commit_show.diff");
const TRUNCATED: &str = include_str!("fixtures/truncated.diff");

#[test]
fn a_small_diff_is_one_file_with_its_hunks_and_counts() {
    let patch = Patch::parse(SMALL);
    assert!(patch.commit.is_none() && patch.notes.is_empty() && patch.truncated.is_none());
    let [file] = patch.files.as_slice() else {
        panic!("one file, got {}", patch.files.len());
    };
    assert_eq!(file.path(), "src/retry.rs");
    assert_eq!(file.status, FileStatus::Modified);
    assert_eq!((file.additions(), file.deletions()), (4, 3));
    assert_eq!(file.hunks.len(), 2);
    assert_eq!(file.hunks[1].section, "impl Backoff {");
    assert_eq!(patch.totals(), (4, 3));
}

#[test]
fn a_changed_line_pair_carries_its_word_changes() {
    let patch = Patch::parse(SMALL);
    let removed = patch.files[0].hunks[1]
        .lines
        .iter()
        .find(|line| line.kind == LineKind::Removed)
        .unwrap();
    assert_eq!(removed.text, "        self.attempt >= limit");
    let changed: Vec<&str> = removed
        .changes
        .iter()
        .map(|range| &removed.text[range.clone()])
        .collect();
    assert_eq!(changed, ["="]);
}

#[test]
fn a_file_with_no_trailing_newline_marks_the_line_and_adds_no_row() {
    let patch = Patch::parse(NO_TRAILING_NEWLINE);
    let lines = &patch.files[0].hunks[0].lines;
    assert_eq!(lines.len(), 5, "the marker is not a line of the file");
    let unterminated: Vec<&str> = lines
        .iter()
        .filter(|line| line.no_newline)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(unterminated, ["max_ms = 1000", "jitter = 0.2"]);
}

#[test]
fn added_deleted_binary_and_renamed_files_are_told_apart() {
    let patch = Patch::parse(MIXED);
    let seen: Vec<(&str, FileStatus, bool)> = patch
        .files
        .iter()
        .map(|file| (file.path(), file.status, file.binary))
        .collect();
    assert_eq!(
        seen,
        [
            ("NOTES.md", FileStatus::Added, false),
            ("assets/curve.png", FileStatus::Modified, true),
            ("legacy.toml", FileStatus::Deleted, false),
            ("retry.toml", FileStatus::Modified, false),
            ("src/new_name.rs", FileStatus::Renamed, false),
            ("src/retry.rs", FileStatus::Modified, false),
        ]
    );
    let renamed = &patch.files[4];
    assert_eq!(renamed.old_path.as_deref(), Some("src/old_name.rs"));
    assert_eq!(renamed.hunks.len(), 0);
}

#[test]
fn a_commit_keeps_its_header_apart_from_the_files() {
    let patch = Patch::parse(COMMIT_SHOW);
    assert_eq!(
        patch.commit,
        Some(CommitHeader {
            sha: "c7fec7fc0cb5c8cb9d0a2fcbd30015db793ecd0d".to_owned(),
            author: "Ada Example".to_owned(),
            date: "Tue Dec 1 10:00:00 2026 +0000".to_owned(),
            subject: "Add jitter to retry backoff".to_owned(),
            body: "Clients that failed together should not retry together.".to_owned(),
        })
    );
    assert_eq!(patch.commit.as_ref().unwrap().short_sha(), "c7fec7f");
    assert_eq!(patch.notes, Vec::<String>::new());
    assert_eq!(patch.files.len(), 6, "the stat table is not read as files");
    assert_eq!(patch.files[0].path(), "NOTES.md");
}

#[test]
fn a_truncated_diff_reports_the_limit_and_keeps_what_arrived() {
    let patch = Patch::parse(TRUNCATED);
    assert_eq!(
        patch.truncated,
        Some(Truncation {
            limit_bytes: 200_000
        })
    );
    let [file] = patch.files.as_slice() else {
        panic!("one file, got {}", patch.files.len());
    };
    assert_eq!(file.path(), "big.txt");
    let lines = &file.hunks[0].lines;
    assert_eq!(lines.len(), 24);
    assert!(
        lines.iter().all(|line| !line.text.contains("truncated")),
        "the notice is not a line of the file"
    );
}

#[test]
fn only_the_daemons_own_last_line_counts_as_a_truncation_notice() {
    let quoted = SMALL.replace(
        "/// The wait before the next attempt.",
        "[Diff truncated after 200000 bytes. Open the file for full context.]",
    );
    assert!(Patch::parse(&quoted).truncated.is_none());
    assert!(
        Patch::parse("[Diff truncated after many bytes.]\n")
            .truncated
            .is_none()
    );
    let alone = "[Diff truncated after 64 bytes. Open the file for full context.]\n";
    let patch = Patch::parse(alone);
    assert_eq!(patch.truncated, Some(Truncation { limit_bytes: 64 }));
    assert_eq!(patch.files.len(), 0);
}

#[test]
fn empty_and_unknown_text_do_not_invent_files() {
    assert!(Patch::parse("").is_empty());
    assert!(Patch::parse("\n\n").is_empty());
    let prose = Patch::parse(
        "something unexpected\ndiff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n",
    );
    assert_eq!(prose.notes, ["something unexpected"]);
    assert_eq!(prose.files.len(), 1);
}

#[test]
fn a_commit_with_no_files_is_still_a_commit() {
    let patch = Patch::parse("commit abc1234\nAuthor: Ada <a@b.c>\nDate:   today\n\n    Empty\n");
    assert_eq!(patch.commit.unwrap().subject, "Empty");
    assert_eq!(patch.files.len(), 0);
}

#[test]
fn copied_lines_keep_their_signs() {
    let patch = Patch::parse(SMALL);
    let file = &patch.files[0];
    let text = signed_text(
        file,
        LineRef::new(Side::Old, 42),
        LineRef::new(Side::New, 45),
    )
    .unwrap();
    assert_eq!(
        text,
        "     pub fn exhausted(&self, limit: u32) -> bool {\n\
         -        self.attempt >= limit\n\
         +        self.attempt > limit\n\
         \x20    }"
    );
    let backwards = signed_text(
        file,
        LineRef::new(Side::New, 45),
        LineRef::new(Side::Old, 42),
    );
    assert_eq!(backwards.as_deref(), Some(text.as_str()));
    assert!(
        signed_text(
            file,
            LineRef::new(Side::New, 9000),
            LineRef::new(Side::New, 9000)
        )
        .is_none()
    );
}
