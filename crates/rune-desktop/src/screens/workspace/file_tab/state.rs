use std::collections::BTreeMap;

use rune::TextEdit;

use super::super::Fetch;
use super::seams::DiffText;
use crate::domain::language::{Language, Preview};
use crate::domain::workspace_file::{FileComment, FileRefusal, READ_ONLY_FROM_BYTES};

/// Which view of the file is showing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// What changed. Where a file opens, as in the Electron app.
    #[default]
    Diff,
    Edit,
    Preview,
}

/// How reading the file's text stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TextLoad {
    /// Not asked for yet: only Edit and Preview need the text.
    #[default]
    Unread,
    Loading,
    Ready,
    Refused(FileRefusal),
}

/// How the last save went.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SaveState {
    #[default]
    Idle,
    Saving,
    Saved,
    /// Holds the reason, written for people.
    Failed(String),
}

/// An edit set aside when its file left the tab.
struct Draft {
    text: String,
    /// The file's text when the edit was made, to tell whether the file
    /// changed underneath it while it was away.
    base: String,
}

/// The file's text and what has been done to it.
#[derive(Default)]
pub struct Editor {
    pub load: TextLoad,
    pub buffer: TextEdit,
    /// The file as the daemon last had it: what a save would replace.
    pub on_disk: String,
    pub dirty: bool,
    pub read_only: bool,
    pub save: SaveState,
    /// The file changed on disk under an unsaved edit. Holds the new text.
    pub conflict: Option<String>,
    /// Counts reads and writes sent. An answer carrying an older number is
    /// about a file state that no longer holds, and is dropped.
    pub(super) revision: u64,
    draft: Option<Draft>,
}

impl Editor {
    pub(super) fn next_revision(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }

    /// Take the file's text from the daemon for the first time, laying any
    /// set-aside edit back over it.
    pub(super) fn loaded(&mut self, content: String) {
        self.read_only = content.len() >= READ_ONLY_FROM_BYTES;
        let draft = self.draft.take().filter(|_| !self.read_only);
        match draft {
            Some(draft) if draft.text != content => {
                self.conflict = (draft.base != content).then(|| content.clone());
                self.buffer = TextEdit::new(draft.text);
                self.on_disk = draft.base;
                self.dirty = true;
            }
            _ => self.show(content),
        }
        self.load = TextLoad::Ready;
    }

    /// Show `content` as the file's text, with nothing unsaved.
    pub(super) fn show(&mut self, content: String) {
        self.buffer.replace_text(content.clone());
        self.on_disk = content;
        self.dirty = false;
        self.conflict = None;
    }

    pub(super) fn refresh_dirty(&mut self) {
        self.dirty = self.buffer.text != self.on_disk;
    }

    fn park(&self) -> Option<Draft> {
        self.dirty.then(|| Draft {
            text: self.buffer.text.clone(),
            base: self.on_disk.clone(),
        })
    }
}

/// The review comments on the open file, and the form that adds one.
#[derive(Default)]
pub struct Comments {
    pub load: Fetch<Vec<FileComment>>,
    pub line: TextEdit,
    pub body: TextEdit,
    pub adding: bool,
}

/// The file in the tab.
pub struct OpenFile {
    pub path: String,
    pub language: Language,
    pub mode: Mode,
    pub editor: Editor,
    pub comments: Comments,
    pub diff: DiffText,
}

impl OpenFile {
    fn new(path: &str, draft: Option<Draft>) -> Self {
        Self {
            path: path.to_owned(),
            language: Language::of(path),
            mode: Mode::default(),
            editor: Editor {
                draft,
                ..Editor::default()
            },
            comments: Comments::default(),
            diff: DiffText::default(),
        }
    }

    /// The views this file has, in the order the switch lists them.
    #[must_use]
    pub fn modes(&self) -> Vec<Mode> {
        let mut modes = vec![Mode::Diff, Mode::Edit];
        if self.language.preview == Some(Preview::Markdown) {
            modes.push(Mode::Preview);
        }
        modes
    }

    /// Whether the save command has anything to act on: the text is here
    /// and may be changed.
    #[must_use]
    pub fn can_save(&self) -> bool {
        self.mode != Mode::Diff && self.editor.load == TextLoad::Ready && !self.editor.read_only
    }

    /// Whether the tab holds an edit that is not on disk, in the editor or
    /// still set aside waiting for the text to load.
    #[must_use]
    pub const fn has_unsaved(&self) -> bool {
        self.editor.dirty || self.editor.draft.is_some()
    }
}

/// One workspace's file tab.
#[derive(Default)]
pub struct FileTab {
    pub open: Option<OpenFile>,
    /// Unsaved edits to files that are not in the tab right now, by path.
    drafts: BTreeMap<String, Draft>,
}

impl FileTab {
    /// Put `path` in the tab. The file that was there keeps its unsaved
    /// edit, set aside under its own path.
    pub(super) fn open(&mut self, path: &str) {
        self.close();
        let draft = self.drafts.remove(path);
        self.open = Some(OpenFile::new(path, draft));
    }

    pub(super) fn close(&mut self) {
        let Some(file) = self.open.take() else {
            return;
        };
        let draft = file.editor.park().or(file.editor.draft);
        if let Some(draft) = draft {
            self.drafts.insert(file.path, draft);
        }
    }

    /// Whether `path` has an edit set aside.
    #[must_use]
    pub fn has_draft(&self, path: &str) -> bool {
        self.drafts.contains_key(path)
    }
}

#[derive(Default)]
pub struct State {
    tabs: BTreeMap<String, FileTab>,
    blank: FileTab,
}

impl State {
    #[must_use]
    pub fn tab(&self, workspace: &str) -> &FileTab {
        self.tabs.get(workspace).unwrap_or(&self.blank)
    }

    pub(in crate::screens::workspace) fn tab_mut(&mut self, workspace: &str) -> &mut FileTab {
        self.tabs.entry(workspace.to_owned()).or_default()
    }

    /// The open file of `workspace`, if it is still `path`.
    pub(super) fn file_mut(&mut self, workspace: &str, path: &str) -> Option<&mut OpenFile> {
        self.tabs
            .get_mut(workspace)?
            .open
            .as_mut()
            .filter(|file| file.path == path)
    }

    pub(in crate::screens::workspace) fn rename(&mut self, from: &str, to: &str) {
        if let Some(tab) = self.tabs.remove(from) {
            self.tabs.insert(to.to_owned(), tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Editor, FileTab, Mode, TextLoad};

    fn edit(tab: &mut FileTab, text: &str) {
        let editor = &mut tab.open.as_mut().unwrap().editor;
        editor.buffer.replace_text(text);
        editor.refresh_dirty();
    }

    #[test]
    fn an_unsaved_edit_is_set_aside_and_comes_back() {
        let mut tab = FileTab::default();
        tab.open("a.rs");
        tab.open.as_mut().unwrap().editor.loaded("one\n".to_owned());
        edit(&mut tab, "one\ntwo\n");

        tab.open("b.rs");
        assert!(tab.has_draft("a.rs"));
        tab.open("a.rs");
        assert!(!tab.has_draft("a.rs"), "the edit moved back into the tab");
        let file = tab.open.as_mut().unwrap();
        assert!(file.has_unsaved(), "even before its text has loaded again");
        file.editor.loaded("one\n".to_owned());
        assert_eq!(file.editor.buffer.text, "one\ntwo\n");
        assert!(file.editor.dirty);
        assert_eq!(file.editor.conflict, None);
    }

    #[test]
    fn a_clean_file_leaves_nothing_behind() {
        let mut tab = FileTab::default();
        tab.open("a.rs");
        tab.open.as_mut().unwrap().editor.loaded("one\n".to_owned());
        tab.close();
        assert!(!tab.has_draft("a.rs"));
        assert!(tab.open.is_none());
    }

    #[test]
    fn an_edit_set_aside_before_its_text_loaded_is_kept() {
        let mut tab = FileTab::default();
        tab.open("a.rs");
        tab.open.as_mut().unwrap().editor.loaded("one\n".to_owned());
        edit(&mut tab, "mine\n");
        tab.open("b.rs");
        tab.open("a.rs");
        // Closed again while still in Diff: the text was never re-read.
        tab.open("b.rs");
        assert!(tab.has_draft("a.rs"));
    }

    #[test]
    fn a_file_that_changed_while_its_edit_was_away_is_a_conflict() {
        let mut tab = FileTab::default();
        tab.open("a.rs");
        tab.open.as_mut().unwrap().editor.loaded("one\n".to_owned());
        edit(&mut tab, "mine\n");
        tab.close();
        tab.open("a.rs");
        let editor = &mut tab.open.as_mut().unwrap().editor;
        editor.loaded("theirs\n".to_owned());
        assert_eq!(editor.buffer.text, "mine\n");
        assert_eq!(editor.conflict.as_deref(), Some("theirs\n"));
    }

    #[test]
    fn an_edit_the_file_caught_up_with_is_no_longer_unsaved() {
        let mut tab = FileTab::default();
        tab.open("a.rs");
        tab.open.as_mut().unwrap().editor.loaded("one\n".to_owned());
        edit(&mut tab, "two\n");
        tab.close();
        tab.open("a.rs");
        let editor = &mut tab.open.as_mut().unwrap().editor;
        editor.loaded("two\n".to_owned());
        assert!(!editor.dirty);
        assert_eq!(editor.conflict, None);
    }

    #[test]
    fn a_large_file_opens_read_only() {
        let mut editor = Editor::default();
        editor.loaded("x".repeat(super::READ_ONLY_FROM_BYTES));
        assert!(editor.read_only);
        assert_eq!(editor.load, TextLoad::Ready);
        let mut small = Editor::default();
        small.loaded("x".to_owned());
        assert!(!small.read_only);
    }

    #[test]
    fn only_markdown_has_a_preview() {
        let mut tab = FileTab::default();
        tab.open("README.md");
        assert_eq!(
            tab.open.as_ref().unwrap().modes(),
            [Mode::Diff, Mode::Edit, Mode::Preview]
        );
        tab.open("main.rs");
        assert_eq!(tab.open.as_ref().unwrap().modes(), [Mode::Diff, Mode::Edit]);
    }
}
