use archductor_core::archcar::protocol::WorkspaceChangeScope;
use archductor_core::workspace::ReviewComment;

use super::super::diff_viewer;
use super::{disk, in_diff, review};
use super::state::{Mode, Place, SaveState, TextLoad};
use super::super::workbench::{self, model::PanelId};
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
    /// Open `path` on every change the workspace has made to it.
    Open {
        workspace: String,
        path: String,
    },
    /// Open `path` on its changes within `scope`, as the Changes list does.
    OpenIn {
        workspace: String,
        path: String,
        scope: WorkspaceChangeScope,
    },
    /// Open `path` in the editor with the text at `place` marked and in view.
    OpenAt {
        workspace: String,
        path: String,
        place: Place,
    },
    Close(String),
    SetMode {
        workspace: String,
        mode: Mode,
    },
    /// The workspace came on screen, or its files moved: read again what is
    /// showing.
    Refresh(String),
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
    ResolveComment {
        workspace: String,
        id: i64,
    },
    /// Someone added or resolved a comment: read the open file's again.
    CommentsChanged(String),
    CommentAdded {
        workspace: String,
        path: String,
        result: Result<ReviewComment, DaemonError>,
    },
}

/// `diff`: the file was chosen for its changes, as the Changes list does,
/// so it shows them even when it is already open on another view.
fn open(app: &mut AppState, workspace: &str, path: &str, scope: WorkspaceChangeScope, diff: bool) {
    // WP-12: a file opened again comes back in front of the chat.
    super::super::chat_tabs::file_opened(app, workspace);
    // The file tab lives in the chat panel. Wherever a file is opened from,
    // that panel comes on show if it was folded away or hidden. The
    // workbench is the one for the pane with focus.
    if app.nav.workspace() == Some(workspace) {
        workbench::update(app, workbench::Msg::Reveal(PanelId::Chat));
    }
    let tab = app.screens.workspace.file_tab.tab_mut(workspace);
    match &mut tab.open {
        // The same file again: it keeps its edit, and its view unless it
        // was chosen for its changes or asked for in another scope.
        Some(file) if file.path == path => {
            if diff || file.scope != scope {
                file.mode = Mode::Diff;
            }
            file.scope = scope;
        }
        _ => {
            tab.open(path, scope);
            review::read_comments(app, workspace, path);
        }
    }
    // A commit that was in front gives way to the file just asked for.
    if super::super::review::commit_open(app, workspace) {
        diff_viewer::update(app, diff_viewer::Msg::Close(workspace.to_owned()));
    }
    show_diff(app, workspace);
}

/// The place is in the file's text, so the file shows that and not its diff.
fn open_at(app: &mut AppState, workspace: &str, path: &str, place: Place) {
    open(app, workspace, path, WorkspaceChangeScope::All, false);
    let mode = Msg::SetMode {
        workspace: workspace.to_owned(),
        mode: Mode::Edit,
    };
    update(app, mode);
    if let Some(file) = open_file(app, workspace) {
        file.editor.go_to(place);
    }
}

/// Have the diff view show the open file's changes, when Diff is the view
/// on show. A commit that was open there gives way.
pub(in crate::screens::workspace) fn show_diff(app: &mut AppState, workspace: &str) {
    let Some(file) = &app.screens.workspace.file_tab.tab(workspace).open else {
        return;
    };
    if file.mode != Mode::Diff {
        return;
    }
    let open = diff_viewer::Msg::OpenFile {
        workspace: workspace.to_owned(),
        path: file.path.clone(),
        scope: file.scope.clone(),
    };
    diff_viewer::came_back(app, workspace);
    diff_viewer::update(app, open);
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Open { workspace, path } => {
            open(app, &workspace, &path, WorkspaceChangeScope::All, false);
        }
        Msg::OpenIn {
            workspace,
            path,
            scope,
        } => open(app, &workspace, &path, scope, true),
        Msg::OpenAt {
            workspace,
            path,
            place,
        } => open_at(app, &workspace, &path, place),
        Msg::Close(workspace) => {
            app.screens.workspace.file_tab.tab_mut(&workspace).close();
            // The diff was this file's; a commit on show is not.
            let viewer = app.screens.workspace.diff_viewer.viewer(&workspace);
            if viewer.open_file().is_some() {
                diff_viewer::update(app, diff_viewer::Msg::Close(workspace));
            }
        }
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
            if mode == Mode::Diff {
                show_diff(app, &workspace);
            }
        }
        Msg::Refresh(workspace) => {
            let Some(file) = open_file(app, &workspace) else {
                return;
            };
            // A save in flight will bring the file's new state itself. The
            // diff re-reads itself on the same news.
            let reread =
                file.editor.load == TextLoad::Ready && file.editor.save != SaveState::Saving;
            if reread {
                disk::read_text(app, &workspace);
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
                file.editor.forget_found();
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
                in_diff::place(app, &workspace);
            }
        }
        Msg::AddComment(workspace) => review::add_comment(app, &workspace),
        Msg::ResolveComment { workspace, id } => review::resolve_comment(app, &workspace, id),
        Msg::CommentsChanged(workspace) => {
            let open = &app.screens.workspace.file_tab.tab(&workspace).open;
            if let Some(path) = open.as_ref().map(|file| file.path.clone()) {
                review::read_comments(app, &workspace, &path);
            }
        }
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
