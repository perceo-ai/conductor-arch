//! Parser cases the Electron diff view handled that the recorded fixtures do
//! not reach (`docs/rune/parity/04-panels.md`, section 3).

use rune_kit::diff::{FileStatus, LineKind};

use super::super::Patch;

const HEADERLESS: &str = "\
--- a/src/limit.rs
+++ b/src/limit.rs
@@ -3,3 +3,3 @@ pub fn limit() -> u32 {
     let base = 4;
-    base * 2
+    base * 3
 }
";

#[test]
fn a_patch_with_no_git_header_is_still_one_file() {
    let patch = Patch::parse(HEADERLESS);
    assert!(
        patch.notes.is_empty(),
        "no line was set aside: {:?}",
        patch.notes
    );
    let [file] = patch.files.as_slice() else {
        panic!("one file, got {}", patch.files.len());
    };
    assert!(file.path().ends_with("src/limit.rs"), "{}", file.path());
    assert_eq!(file.status, FileStatus::Modified);
    assert_eq!((file.additions(), file.deletions()), (1, 1));
}

#[test]
fn a_hunk_keeps_where_it_starts_and_the_words_after_its_range() {
    let patch = Patch::parse(HEADERLESS);
    let hunk = &patch.files[0].hunks[0];
    assert_eq!((hunk.old_start, hunk.old_count), (3, 3));
    assert_eq!((hunk.new_start, hunk.new_count), (3, 3));
    assert_eq!(hunk.section, "pub fn limit() -> u32 {");
    let kinds: Vec<LineKind> = hunk.lines.iter().map(|line| line.kind).collect();
    assert_eq!(
        kinds,
        [
            LineKind::Context,
            LineKind::Removed,
            LineKind::Added,
            LineKind::Context,
        ]
    );
}

#[test]
fn only_a_changed_pair_of_lines_carries_word_changes() {
    let patch = Patch::parse(HEADERLESS);
    let lines = &patch.files[0].hunks[0].lines;
    let marked = |text: &str| -> Vec<&str> {
        let line = lines.iter().find(|line| line.text == text).unwrap();
        line.changes
            .iter()
            .map(|range| &line.text[range.clone()])
            .collect()
    };
    assert_eq!(marked("    base * 2"), ["2"]);
    assert_eq!(marked("    base * 3"), ["3"]);
    assert!(
        marked("    let base = 4;").is_empty(),
        "an unchanged line has none"
    );
}
