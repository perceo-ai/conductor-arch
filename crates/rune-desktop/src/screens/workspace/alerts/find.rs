//! Whose a chat is: an Archductor's, or a workspace's.
//!
//! An event names its chat by number and nothing else, and so does a click
//! on a notification. What the app holds answers first. When it does not
//! know the chat (the Archductors have not been read yet, or one was just
//! made elsewhere), the daemon is asked.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archductors::{Archductor, is_home_workspace};

use super::model;
use crate::daemon::{DaemonError, Transport, inventory};
use crate::expect_response;
use crate::state::AppState;

/// Where a chat belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Home {
    Archductor(Archductor),
    /// The name of the workspace the chat is in.
    Workspace(String),
}

impl Home {
    /// A workspace by name. The hidden workspace every Archductor's chat
    /// lives in is no answer: it does not say which Archductor.
    pub(super) fn workspace(name: &str) -> Option<Self> {
        (!name.is_empty() && !is_home_workspace(name)).then(|| Self::Workspace(name.to_owned()))
    }
}

/// Whose chat `thread_id` is, as far as the app knows already.
pub(super) fn known(app: &AppState, thread_id: i64) -> Option<Home> {
    let mut archductors = app.inventory.archductors().iter();
    archductors
        .find(|archductor| archductor.thread_id == thread_id)
        .cloned()
        .map(Home::Archductor)
        .or_else(|| model::place(app, thread_id).and_then(Home::workspace))
}

/// Ask the daemon whose chat `thread_id` is. `then` always runs: with
/// `Ok(None)` when no open chat has that number.
pub(super) fn ask(
    app: &AppState,
    thread_id: i64,
    then: impl FnOnce(&mut AppState, Result<Option<Home>, DaemonError>) + Send + 'static,
) {
    app.daemon
        .run(move |transport| look_up(transport, thread_id), then);
}

fn look_up(transport: &dyn Transport, thread_id: i64) -> Result<Option<Home>, DaemonError> {
    let archductor = inventory::archductors(transport)?
        .into_iter()
        .find(|archductor| archductor.thread_id == thread_id);
    if let Some(archductor) = archductor {
        return Ok(Some(Home::Archductor(archductor)));
    }
    let chats = expect_response!(
        transport.send(ArchcarRequest::GetInventorySnapshot)?,
        ArchcarResponse::InventorySnapshot { chat_threads, .. } => chat_threads
    )?;
    Ok(chats
        .into_iter()
        .find(|(_, threads)| threads.iter().any(|thread| thread.id == thread_id))
        .and_then(|(workspace, _)| Home::workspace(&workspace)))
}
