//! What a diff view keeps between frames.

use std::collections::BTreeSet;

use rune::Tx;
use rune_kit::diff::{Annotation, DiffState, FileDiff, LineRange, LineRef, Side};

use crate::domain::patch::{CommitHeader, Patch, Truncation, signed_text};

/// One diff on screen: the files, what is folded and selected in them, and
/// what the daemon said around the patch.
#[derive(Default)]
pub struct DiffPane {
    commit: Option<CommitHeader>,
    notes: Vec<String>,
    truncated: Option<Truncation>,
    state: DiffState,
}

impl DiffPane {
    /// Show `patch`. Files the person had folded stay folded when the same
    /// path is still there, so a refresh does not undo their reading.
    pub fn show(&mut self, patch: Patch) {
        let folded: BTreeSet<String> = self
            .state
            .files()
            .iter()
            .enumerate()
            .filter(|(index, _)| self.state.collapsed(*index))
            .map(|(_, file)| file.path().to_owned())
            .collect();
        self.commit = patch.commit;
        self.notes = patch.notes;
        self.truncated = patch.truncated;
        self.state.set_files(patch.files);
        let refold: Vec<usize> = self
            .state
            .files()
            .iter()
            .enumerate()
            .filter(|(_, file)| folded.contains(file.path()))
            .map(|(index, _)| index)
            .collect();
        for index in refold {
            self.state.set_collapsed(index, true);
        }
    }

    /// Forget everything shown.
    ///
    /// The kit's state is emptied, not replaced: it counts its revisions,
    /// the view remembers rows by that count, and a fresh state would start
    /// the count over and bring back rows of the diff before.
    pub fn clear(&mut self) {
        self.commit = None;
        self.notes.clear();
        self.truncated = None;
        self.state.set_files(Vec::new());
    }

    #[must_use]
    pub const fn commit(&self) -> Option<&CommitHeader> {
        self.commit.as_ref()
    }

    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    #[must_use]
    pub const fn truncated(&self) -> Option<Truncation> {
        self.truncated
    }

    /// No file to draw. A commit with no files still has a header to show.
    #[must_use]
    pub fn has_files(&self) -> bool {
        !self.state.files().is_empty()
    }

    /// The path of the file at `index`, as the fetch-text hook names it.
    #[must_use]
    pub fn path(&self, index: usize) -> Option<&str> {
        self.state.files().get(index).map(FileDiff::path)
    }

    /// Give the view a file's whole text, so its folded lines can open.
    pub fn attach_text(&mut self, index: usize, text: &str) {
        self.state.attach_file_text(index, text);
    }

    /// The file's whole text could not be read: its folds stay closed.
    pub fn text_unavailable(&mut self, index: usize) {
        self.state.fail_file_text(index);
    }

    /// Show `marks` under their lines. The same ones again change nothing,
    /// so the drawn rows are kept.
    pub fn annotate(&mut self, marks: Vec<Annotation>) {
        if self.state.annotations() != marks {
            self.state.set_annotations(marks);
        }
    }

    /// Scroll to `line` of the first file as it is now.
    pub fn scroll_to_line(&mut self, line: u32, tx: &mut Tx) {
        let at = LineRef {
            side: Side::New,
            line,
        };
        self.state.scroll_to_line(0, at, tx);
    }

    /// How many lines are selected by their numbers.
    #[must_use]
    pub fn selected_lines(&self) -> usize {
        self.selected_text()
            .map_or(0, |text| text.lines().count().max(1))
    }

    /// The selected lines, each with its sign: what copying them gives.
    #[must_use]
    pub fn selected_text(&self) -> Option<String> {
        let selection = self.state.selection()?;
        let file = self.state.files().get(selection.file)?;
        signed_text(file, selection.start, selection.end)
    }

    /// Select lines by their numbers, as dragging down the gutter does.
    pub fn select(&mut self, lines: LineRange) {
        self.state.set_selection(Some(lines));
    }

    pub fn clear_selection(&mut self) {
        self.state.set_selection(None);
    }

    pub(super) const fn state(&self) -> &DiffState {
        &self.state
    }

    pub(super) const fn state_mut(&mut self) -> &mut DiffState {
        &mut self.state
    }
}
