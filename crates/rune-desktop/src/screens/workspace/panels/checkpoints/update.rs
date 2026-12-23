use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::workspace::Checkpoint;
use rune::TextEdit;

use super::super::{Resource, Ticket, read};
use super::{Comparison, Diff, State, title};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::checkpoints as copy;
use crate::ui::AsyncAction;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;

#[derive(Debug, Clone)]
pub enum Msg {
    Load,
    /// Create a checkpoint with the message that is typed.
    Create,
    Created(Result<Checkpoint, DaemonError>),
    /// Open this checkpoint's comparison, or close it if it is open.
    Compare(i64),
    Compared {
        checkpoint: i64,
        /// Which read of the comparison this answers.
        ticket: Ticket,
        result: Result<(String, bool), DaemonError>,
    },
    /// Ask before restoring: it discards work.
    AskRestore(i64),
    Restore(i64),
    Restored(Result<Checkpoint, DaemonError>),
    AskDelete(i64),
    Delete(i64),
    Deleted {
        title: String,
        result: Result<(), DaemonError>,
    },
}

fn state_mut<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut State> {
    let panels = app.screens.workspace.panels.of_mut(workspace)?;
    Some(&mut panels.checkpoints)
}

pub fn update(app: &mut AppState, workspace: &str, msg: Msg) {
    match msg {
        Msg::Load => load(app, workspace),
        Msg::Create => create(app, workspace),
        Msg::Created(result) => {
            let done = result.map(|checkpoint| {
                if let Some(state) = state_mut(app, workspace) {
                    state.draft = TextEdit::new("");
                }
                copy::created(title(&checkpoint))
            });
            finish(app, workspace, done, copy::not_created);
        }
        Msg::Compare(checkpoint) => compare(app, workspace, checkpoint),
        Msg::Compared {
            checkpoint,
            ticket,
            result,
        } => {
            // An answer for a comparison the person has closed is dropped.
            if let Some(state) = state_mut(app, workspace)
                && let Some(open) = &mut state.comparison
                && open.checkpoint == checkpoint
            {
                open.diff.settle(
                    ticket,
                    result.map(|(text, truncated)| Diff { text, truncated }),
                );
            }
        }
        Msg::AskRestore(checkpoint) => ask_restore(app, workspace, checkpoint),
        Msg::Restore(checkpoint) => act(
            app,
            workspace,
            ArchcarRequest::RestoreCheckpoint {
                workspace: workspace.to_owned(),
                checkpoint_id: checkpoint,
            },
            |response| {
                Msg::Restored(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::CheckpointSaved { checkpoint } => checkpoint)
                }))
            },
        ),
        Msg::Restored(result) => {
            let done = result.map(|checkpoint| copy::restored(title(&checkpoint)));
            finish(app, workspace, done, copy::not_restored);
        }
        Msg::AskDelete(checkpoint) => ask_delete(app, workspace, checkpoint),
        Msg::Delete(checkpoint) => delete(app, workspace, checkpoint),
        Msg::Deleted { title, result } => {
            finish(app, workspace, result.map(|()| copy::deleted(&title)), copy::not_deleted);
        }
    }
}

/// Read the list, and the open comparison with it: the files it compares
/// against may have moved.
fn load(app: &mut AppState, workspace: &str) {
    read(
        app,
        workspace,
        ArchcarRequest::ListCheckpoints {
            workspace: workspace.to_owned(),
        },
        |panels| &mut panels.checkpoints.list,
        |response| expect_response!(response, ArchcarResponse::Checkpoints { checkpoints, .. } => checkpoints),
    );
    let open = state_mut(app, workspace).and_then(|state| Some(state.comparison.as_ref()?.checkpoint));
    if let Some(checkpoint) = open {
        read_comparison(app, workspace, checkpoint);
    }
}

/// Send a request that changes something, once: a second press while the
/// first is running does nothing.
fn act(
    app: &mut AppState,
    workspace: &str,
    request: ArchcarRequest,
    answer: impl FnOnce(Result<ArchcarResponse, DaemonError>) -> Msg + Send + 'static,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    if state.action.is_busy() {
        return;
    }
    state.action = AsyncAction::Busy;
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        update(app, &workspace, answer(response));
    });
}

/// Say how an action went, then read the list again.
fn finish(
    app: &mut AppState,
    workspace: &str,
    result: Result<String, DaemonError>,
    failed: fn(&str) -> String,
) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    state.action = match result {
        Ok(message) => AsyncAction::Done(message),
        Err(DaemonError::Superseded) => AsyncAction::Idle,
        Err(error) => AsyncAction::Failed(failed(&error.to_string())),
    };
    load(app, workspace);
}

fn create(app: &mut AppState, workspace: &str) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    let message = state.draft.text.trim().to_owned();
    if message.is_empty() {
        return;
    }
    let request = ArchcarRequest::CreateCheckpoint {
        workspace: workspace.to_owned(),
        message,
    };
    act(app, workspace, request, |response| {
        Msg::Created(response.and_then(|response| {
            expect_response!(response, ArchcarResponse::CheckpointSaved { checkpoint } => checkpoint)
        }))
    });
}

fn compare(app: &mut AppState, workspace: &str, checkpoint: i64) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    let was_open = state
        .comparison
        .take()
        .is_some_and(|open| open.checkpoint == checkpoint);
    if was_open {
        return;
    }
    state.comparison = Some(Comparison {
        checkpoint,
        diff: Resource::default(),
    });
    read_comparison(app, workspace, checkpoint);
}

fn read_comparison(app: &mut AppState, workspace: &str, checkpoint: i64) {
    let Some(open) = state_mut(app, workspace).and_then(|state| state.comparison.as_mut()) else {
        return;
    };
    let ticket = open.diff.begin();
    let request = ArchcarRequest::CompareCheckpoint {
        workspace: workspace.to_owned(),
        checkpoint_id: checkpoint,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::CheckpointDiff { diff, truncated, .. } => (diff, truncated)
            )
        });
        update(
            app,
            &workspace,
            Msg::Compared {
                checkpoint,
                ticket,
                result,
            },
        );
    });
}

fn ask_restore(app: &mut AppState, workspace: &str, checkpoint: i64) {
    let Some(name) = state_mut(app, workspace)
        .and_then(|state| state.find(checkpoint).map(|found| title(found).to_owned()))
    else {
        return;
    };
    let changed = app
        .inventory
        .workspace(workspace)
        .map(|facts| facts.changed_files);
    let workspace = workspace.to_owned();
    let prompt = Prompt::confirm(
        copy::RESTORE_TITLE,
        &copy::restore_detail(&name, changed),
        copy::RESTORE_CONFIRM,
        move |app| update(app, &workspace, Msg::Restore(checkpoint)),
    )
    .destructive()
    .opener(&format!("checkpoint-{checkpoint}-restore"));
    overlay::ask(app, prompt);
}

fn ask_delete(app: &mut AppState, workspace: &str, checkpoint: i64) {
    let Some(name) = state_mut(app, workspace)
        .and_then(|state| state.find(checkpoint).map(|found| title(found).to_owned()))
    else {
        return;
    };
    let workspace = workspace.to_owned();
    let prompt = Prompt::confirm(
        copy::DELETE_TITLE,
        &copy::delete_detail(&name),
        copy::DELETE_CONFIRM,
        move |app| update(app, &workspace, Msg::Delete(checkpoint)),
    )
    .destructive()
    .opener(&format!("checkpoint-{checkpoint}-delete"));
    overlay::ask(app, prompt);
}

fn delete(app: &mut AppState, workspace: &str, checkpoint: i64) {
    let Some(state) = state_mut(app, workspace) else {
        return;
    };
    let Some(title) = state.find(checkpoint).map(|found| title(found).to_owned()) else {
        return;
    };
    // Its comparison goes with it.
    if state
        .comparison
        .as_ref()
        .is_some_and(|open| open.checkpoint == checkpoint)
    {
        state.comparison = None;
    }
    let request = ArchcarRequest::DeleteCheckpoint {
        workspace: workspace.to_owned(),
        checkpoint_id: checkpoint,
    };
    act(app, workspace, request, move |response| Msg::Deleted {
        title,
        result: response
            .and_then(|response| expect_response!(response, ArchcarResponse::Ack => ())),
    });
}
