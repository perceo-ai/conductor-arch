use archductor_core::workspace::ReviewComment;

use super::{disk, review, seams};
use super::state::{Mode, SaveState, TextLoad};
use crate::daemon::DaemonError;
use crate::domain::workspace_file::comments_on;
use crate::state::AppState;
use crate::strings::files as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;

/// How a save ended, when nothing went wrong on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// The file now holds this text.
    Done(String),
    /// The file had changed on disk, so nothing was written. Holds what it
    /// has now.
    Changed(String),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Open {
        workspace: String,
        path: String,
    },
    Close(String),
    SetMode {
        workspace: String,
        mode: Mode,
    },
    /// The workspace came on screen, or its files moved: read again what is
    /// showing.
    Refresh(String),
    DiffLoaded {
        workspace: String,
        path: String,
        result: Result<String, DaemonError>,
    },
    TextLoaded {
        workspace: String,
        path: String,
        revision: u64,
        result: Result<String, DaemonError>,
    },
    /// Read the text again after a refusal.
    RetryText(String),
    /// Something was typed in the editor.
    Edited(String),
    Save(String),
    Saved {
        workspace: String,
        path: String,
        result: Result<Written, DaemonError>,
    },
    /// The file changed on disk; keep the edit and save over it.
    KeepMine(String),
    /// The file changed on disk; ask before dropping the edit for it.
    AskReload(String),
    Reload(String),
    CommentsLoaded {
        workspace: String,
        path: String,
        result: Result<Vec<ReviewComment>, DaemonError>,
    },
    AddComment(String),
    CommentAdded {
        workspace: String,
        path: String,
        result: Result<ReviewComment, DaemonError>,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Open { workspace, path } => {
            // WP-12: a file opened again comes back in front of the chat.
            super::super::chat_tabs::file_opened(app, &workspace);
            let tab = app.screens.workspace.file_tab.tab_mut(&workspace);
            if tab.open.as_ref().is_some_and(|file| file.path == path) {
                return;
            }
            tab.open(&path);
            seams::read_diff(app, &workspace, &path);
            review::read_comments(app, &workspace, &path);
        }
        Msg::Close(workspace) => app.screens.workspace.file_tab.tab_mut(&workspace).close(),
        Msg::SetMode { workspace, mode } => {
            let Some(file) = open_file(app, &workspace) else {
                return;
            };
            if !file.modes().contains(&mode) {
                return;
            }
            file.mode = mode;
            let needs_text = mode != Mode::Diff && file.editor.load == TextLoad::Unread;
            if needs_text {
                disk::read_text(app, &workspace);
            }
        }
        Msg::Refresh(workspace) => {
            let Some(file) = open_file(app, &workspace) else {
                return;
            };
            let path = file.path.clone();
            // A save in flight will bring the file's new state itself.
            let reread =
                file.editor.load == TextLoad::Ready && file.editor.save != SaveState::Saving;
            seams::read_diff(app, &workspace, &path);
            if reread {
                disk::read_text(app, &workspace);
            }
        }
        Msg::DiffLoaded {
            workspace,
            path,
            result,
        } => {
            if let Some(file) = app.screens.workspace.file_tab.file_mut(&workspace, &path) {
                file.diff.load.settle(result.map_err(|error| error.to_string()));
            }
        }
        Msg::TextLoaded {
            workspace,
            path,
            revision,
            result,
        } => disk::text_loaded(app, &workspace, &path, revision, result),
        Msg::RetryText(workspace) => {
            if let Some(file) = open_file(app, &workspace) {
                file.editor.load = TextLoad::Unread;
                disk::read_text(app, &workspace);
            }
        }
        Msg::Edited(workspace) => {
            if let Some(file) = open_file(app, &workspace) {
                file.editor.refresh_dirty();
                file.editor.save = SaveState::Idle;
            }
        }
        Msg::Save(workspace) => disk::save(app, &workspace),
        Msg::Saved {
            workspace,
            path,
            result,
        } => disk::saved(app, &workspace, &path, result),
        Msg::KeepMine(workspace) => resolve_conflict(app, &workspace, false),
        Msg::AskReload(workspace) => {
            let prompt = Prompt::confirm(
                copy::RELOAD_TITLE,
                copy::RELOAD_DETAIL,
                copy::RELOAD_CONFIRM,
                move |app| update(app, Msg::Reload(workspace.clone())),
            )
            .destructive()
            .opener("file-conflict-reload");
            overlay::ask(app, prompt);
        }
        Msg::Reload(workspace) => resolve_conflict(app, &workspace, true),
        Msg::CommentsLoaded {
            workspace,
            path,
            result,
        } => {
            if let Some(file) = app.screens.workspace.file_tab.file_mut(&workspace, &path) {
                let result = result
                    .map(|records| comments_on(&records, &path))
                    .map_err(|error| error.to_string());
                file.comments.load.settle(result);
            }
        }
        Msg::AddComment(workspace) => review::add_comment(app, &workspace),
        Msg::CommentAdded {
            workspace,
            path,
            result,
        } => review::comment_added(app, &workspace, &path, result),
    }
}

/// Settle a change on disk under an unsaved edit: take the file's new text
/// (`reload`), or keep the edit so the next save replaces that text.
fn resolve_conflict(app: &mut AppState, workspace: &str, reload: bool) {
    let Some(file) = open_file(app, workspace) else {
        return;
    };
    let Some(on_disk) = file.editor.conflict.take() else {
        return;
    };
    if reload {
        file.editor.show(on_disk);
        file.editor.save = SaveState::Idle;
    } else {
        file.editor.on_disk = on_disk;
        file.editor.refresh_dirty();
    }
}

pub(super) fn open_file<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut super::OpenFile> {
    app.screens
        .workspace
        .file_tab
        .tab_mut(workspace)
        .open
        .as_mut()
}
