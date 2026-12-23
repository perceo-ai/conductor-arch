//! Reading the open file and writing it back, and noticing when the copy
//! on disk moved in between.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::state::{SaveState, TextLoad};
use super::update::{Msg, Written, open_file, update};
use crate::daemon::{DaemonError, Transport};
use crate::domain::workspace_file::FileRefusal;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::files as copy;

/// Read the open file's text: the first time for Edit or Preview, and again
/// whenever the workspace's files move, to notice a change on disk.
pub(super) fn read_text(app: &mut AppState, workspace: &str) {
    let Some(file) = open_file(app, workspace) else {
        return;
    };
    if file.editor.load == TextLoad::Unread {
        file.editor.load = TextLoad::Loading;
    }
    let revision = file.editor.next_revision();
    let path = file.path.clone();
    let request = ArchcarRequest::ReadWorkspaceFile {
        workspace: workspace.to_owned(),
        path: path.clone(),
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceFileContent { content, .. } => content)
        });
        update(
            app,
            Msg::TextLoaded {
                workspace,
                path,
                revision,
                result,
            },
        );
    });
}

pub(super) fn text_loaded(
    app: &mut AppState,
    workspace: &str,
    path: &str,
    revision: u64,
    result: Result<String, DaemonError>,
) {
    let Some(file) = app.screens.workspace.file_tab.file_mut(workspace, path) else {
        return;
    };
    let editor = &mut file.editor;
    // An answer from before a later read or a save: the file has moved on.
    if revision != editor.revision {
        return;
    }
    let first = editor.load == TextLoad::Loading;
    match result {
        Ok(content) if first => editor.loaded(content),
        Err(DaemonError::Superseded) if first => editor.load = TextLoad::Unread,
        Err(error) if first => editor.load = TextLoad::Refused(FileRefusal::from_error(&error)),
        Ok(content) if editor.load == TextLoad::Ready && content != editor.on_disk => {
            if editor.dirty {
                // Someone else wrote the file under an unsaved edit.
                editor.conflict = (content != editor.buffer.text).then_some(content);
            } else {
                editor.show(content);
            }
        }
        // A failed re-read keeps what is on screen; so does one that found
        // nothing new.
        _ => {}
    }
}

/// Write the editor's text, unless the file changed on disk since it was
/// read. The daemon overwrites without checking, so the check is made here:
/// one job reads the file, compares, and only then writes.
pub(super) fn save(app: &mut AppState, workspace: &str) {
    let Some(file) = open_file(app, workspace) else {
        return;
    };
    let editor = &mut file.editor;
    let ready = editor.load == TextLoad::Ready
        && editor.dirty
        && !editor.read_only
        && editor.conflict.is_none()
        && editor.save != SaveState::Saving;
    if !ready {
        return;
    }
    editor.save = SaveState::Saving;
    editor.next_revision();
    let (content, expected) = (editor.buffer.text.clone(), editor.on_disk.clone());
    let (workspace, path) = (workspace.to_owned(), file.path.clone());
    let (to, at) = (workspace.clone(), path.clone());
    app.daemon.run(
        move |transport| write_if_unchanged(transport, &to, &at, content, &expected),
        move |app, result| {
            update(
                app,
                Msg::Saved {
                    workspace,
                    path,
                    result,
                },
            );
        },
    );
}

pub(super) fn write_if_unchanged(
    transport: &dyn Transport,
    workspace: &str,
    path: &str,
    content: String,
    expected: &str,
) -> Result<Written, DaemonError> {
    let read = transport.send(ArchcarRequest::ReadWorkspaceFile {
        workspace: workspace.to_owned(),
        path: path.to_owned(),
    });
    match read {
        Ok(ArchcarResponse::WorkspaceFileContent {
            content: on_disk, ..
        }) if on_disk != expected => return Ok(Written::Changed(on_disk)),
        Ok(_) => {}
        // The file is gone: saving puts it back, which loses nobody's work.
        Err(error) if FileRefusal::from_error(&error).is_missing() => {}
        Err(error) => return Err(error),
    }
    let response = transport.send(ArchcarRequest::WriteWorkspaceFile {
        workspace: workspace.to_owned(),
        path: path.to_owned(),
        content: content.clone(),
    })?;
    expect_response!(response, ArchcarResponse::WorkspaceFileWritten { .. } => Written::Done(content))
}

pub(super) fn saved(app: &mut AppState, workspace: &str, path: &str, result: Result<Written, DaemonError>) {
    let Some(file) = app.screens.workspace.file_tab.file_mut(workspace, path) else {
        return;
    };
    let editor = &mut file.editor;
    match result {
        Ok(Written::Done(content)) => {
            editor.on_disk = content;
            // Typing went on while the save was in flight: still unsaved.
            editor.refresh_dirty();
            editor.save = SaveState::Saved;
        }
        Ok(Written::Changed(on_disk)) => {
            editor.conflict = Some(on_disk);
            editor.save = SaveState::Idle;
        }
        Err(DaemonError::Superseded) => editor.save = SaveState::Idle,
        Err(error) => {
            let reason = copy::refusal_detail(&FileRefusal::from_error(&error));
            editor.save = SaveState::Failed(reason);
        }
    }
}
