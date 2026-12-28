//! Starting a workspace: answer once it is recorded, do the slow part after.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use tracing::warn;

use super::{
    broadcast, drain_every_queued_chat_thread, drain_queued_input_for_thread,
    open_lifecycle_workspace_store, spawn_deterministic_naming, InFlight, ServerState,
};
use crate::archcar::protocol::{ArchcarEvent, ArchcarResponse};
use crate::workspace::WorkspaceStore;
use crate::workspace_start::WorkspaceStart;

/// How often to look whether a workspace is ready.
const LOOK_GAP: Duration = Duration::from_secs(1);
/// The same once it has taken longer than [`SOON`].
const SLOW_GAP: Duration = Duration::from_secs(5);
const SOON: Duration = Duration::from_secs(60);
/// A script's end is recorded by whoever started it, moments after. Only one
/// that is gone for this many looks has nobody left to do that.
const LOOKS_BEFORE_DEAD: u32 = 3;

pub(super) fn start(state: &Arc<Mutex<ServerState>>, start: WorkspaceStart) -> ArchcarResponse {
    let (answer, answered) = mpsc::channel();
    let state = Arc::clone(state);
    thread::spawn(move || {
        let mut chat = None;
        let created = {
            // An update must not restart the daemon halfway through.
            let _in_flight = InFlight::enter();
            open_lifecycle_workspace_store(&state).and_then(|store| {
                store.start_workspace(&start, |started| {
                    chat = started.thread_id;
                    let _ = answer.send(ArchcarResponse::WorkspaceStarted {
                        name: started.name,
                        thread_id: started.thread_id,
                    });
                })
            })
        };
        let workspace = match created {
            Ok(Some(workspace)) => workspace,
            // Asked for before: whoever makes it sees to the rest.
            Ok(None) => return,
            Err(err) => {
                // Whoever asked hears it here if nothing was recorded, and
                // from the workspace list otherwise.
                let message = format!("{err:#}");
                warn!(error = %message, "archcar could not make a workspace");
                let _ = answer.send(ArchcarResponse::Error { message });
                announce(&state, None);
                return;
            }
        };
        announce(&state, Some(&workspace.name));
        if let (Some(thread_id), Some(message)) = (chat, &start.first_message) {
            // Only now: naming renames the branch, which has to be there.
            let asked = crate::message_sender::split(&message.text).1;
            spawn_deterministic_naming(&state, thread_id, asked);
            drain_queued_input_for_thread(&state, thread_id);
        }
    });
    answered.recv().unwrap_or_else(|_| ArchcarResponse::Error {
        message: "the workspace could not be created".to_owned(),
    })
}

/// The workspaces somebody already waits for, each in its database.
static FOLLOWED: Mutex<BTreeSet<(PathBuf, i64)>> = Mutex::new(BTreeSet::new());

/// A chat's messages wait for its workspace: look at the queues of the whole
/// workspace again once it is ready. However its setup script ended: an agent
/// can work on a failed setup, and its log is there to read.
///
/// One that could not be made is not waited for.
pub(super) fn follow(
    state: &Arc<Mutex<ServerState>>,
    store: &WorkspaceStore,
    thread_id: i64,
) -> Result<()> {
    let workspace_id = store.get_chat_thread_record(thread_id)?.workspace_id;
    if store.workspace_failed(workspace_id)? && !store.workspace_settles(workspace_id)? {
        return Ok(());
    }
    let key = (store.db_path().to_path_buf(), workspace_id);
    if !followed().insert(key.clone()) {
        return Ok(());
    }
    let state = Arc::clone(state);
    thread::spawn(move || {
        let ready = wait_until_ready(&state, workspace_id);
        // First: a message that comes from here on looks for itself.
        followed().remove(&key);
        if ready {
            drain_workspace(&state, workspace_id);
            announce(&state, None);
        }
    });
    Ok(())
}

fn followed() -> std::sync::MutexGuard<'static, BTreeSet<(PathBuf, i64)>> {
    FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// False when the daemon stops first.
fn wait_until_ready(state: &Arc<Mutex<ServerState>>, workspace_id: i64) -> bool {
    let began = Instant::now();
    let mut waited = false;
    let mut gone: HashMap<i64, u32> = HashMap::new();
    loop {
        let (db_path, stopping) = {
            let guard = state.lock().unwrap();
            (guard.db_path.clone(), guard.shutting_down)
        };
        if stopping {
            return false;
        }
        let settles = WorkspaceStore::open_app(&db_path).and_then(|store| {
            for setup in store.dead_setups(workspace_id)? {
                let looks = gone.entry(setup).or_default();
                *looks += 1;
                if *looks >= LOOKS_BEFORE_DEAD {
                    store.end_dead_setup(setup)?;
                }
            }
            store.workspace_settles(workspace_id)
        });
        match settles {
            Ok(false) => return true,
            Ok(true) => {}
            Err(err) => {
                warn!(workspace_id, error = %format!("{err:#}"), "archcar could not see whether a workspace is ready");
            }
        }
        if !std::mem::replace(&mut waited, true) {
            announce(state, None);
        }
        thread::sleep(if began.elapsed() < SOON {
            LOOK_GAP
        } else {
            SLOW_GAP
        });
    }
}

fn drain_workspace(state: &Arc<Mutex<ServerState>>, workspace_id: i64) {
    let db_path = state.lock().unwrap().db_path.clone();
    match WorkspaceStore::open_app(&db_path).and_then(|store| store.chats_with_queue(workspace_id))
    {
        Ok(chats) => {
            for thread_id in chats {
                drain_queued_input_for_thread(state, thread_id);
            }
        }
        Err(err) => {
            warn!(workspace_id, error = %format!("{err:#}"), "archcar could not send what waited for a workspace");
        }
    }
}

/// After a restart: finish what was being made or deleted. Not before the
/// daemon answers, because fetching a base can take a while.
pub(super) fn carry_on(state: &Arc<Mutex<ServerState>>) {
    let state = Arc::clone(state);
    thread::spawn(move || {
        let recovered = {
            let _in_flight = InFlight::enter();
            open_lifecycle_workspace_store(&state)
        };
        match recovered {
            Ok(_) => {
                announce(&state, None);
                // A first message recorded just now came after the sweep at
                // startup may have looked.
                drain_every_queued_chat_thread(&state);
            }
            Err(err) => {
                warn!(error = %format!("{err:#}"), "archcar workspace recovery failed");
            }
        }
    });
}

fn announce(state: &Arc<Mutex<ServerState>>, workspace: Option<&str>) {
    broadcast(
        &mut state.lock().unwrap(),
        ArchcarEvent::InventoryChanged {
            scope: "workspaces".to_owned(),
            workspace: workspace.map(str::to_owned),
            repository: None,
        },
    );
}

#[cfg(test)]
mod tests;
