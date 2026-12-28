//! Which Archductors are up to being told things.
//!
//! A chat an Archductor watches is silent, because the person hears from the
//! Archductor. That only holds while the Archductor can speak: one whose
//! agent is not running, or whose last turn failed, may never pass a question
//! on. So the daemon says which are running, and a watched chat is silent
//! only under one of those (see [`crate::archductors::looked_after`]).

use std::path::Path;

use tracing::debug;

use super::session::SessionHandle;
use crate::agent_status::{
    derive_activity, session_is_terminal, AgentActivity, TranscriptFactsMemo,
};
use crate::archductors::Archductor;

/// Fill in [`Archductor::running`] from the sessions the daemon holds.
pub(crate) fn note_running(
    archductors: &mut [Archductor],
    sessions: &[SessionHandle],
    transcripts: &TranscriptFactsMemo,
    db_path: &Path,
) {
    for archductor in archductors {
        archductor.running = Some(is_running(archductor, sessions, transcripts, db_path));
    }
}

fn is_running(
    archductor: &Archductor,
    sessions: &[SessionHandle],
    transcripts: &TranscriptFactsMemo,
    db_path: &Path,
) -> bool {
    let live = sessions.iter().find_map(|handle| {
        let snapshot = handle.snapshot.lock().ok()?;
        (snapshot.thread_id == archductor.thread_id
            && !session_is_terminal(snapshot.status.as_str(), snapshot.runtime_state))
        .then_some(snapshot.runtime_state)
    });
    let Some(runtime_state) = live else {
        return false;
    };
    let root = Path::new(&archductor.directory);
    match transcripts.last_turn(db_path, archductor.thread_id, root) {
        Ok(last_turn) => {
            derive_activity(true, Some(runtime_state), 0, last_turn) != AgentActivity::Failed
        }
        // Not knowing how it is doing must not cost anyone a notification.
        Err(err) => {
            debug!(archductor = archductor.id, "last turn unreadable: {err:#}");
            false
        }
    }
}
