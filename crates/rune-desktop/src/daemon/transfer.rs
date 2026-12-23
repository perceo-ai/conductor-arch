//! Copying or moving a workspace between two machines.
//!
//! The work itself is core's `archcar::transfer`, the function the CLI's
//! `remote import` and `remote transfer` call. This is the adapter: it pins
//! a wire to each machine before the first request, so the app switching
//! machine half-way cannot send the second half anywhere else, and it types
//! what the person may be asked next.

use std::sync::Arc;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archcar::transfer::{
    self as core, ChatChoice, Endpoint, Event, Import, Pace, Transfer, TransferError, Wire,
};

pub use archductor_core::archcar::transfer::{Progress, Step};

use super::error::DaemonError;
use super::identity::DaemonId;
use super::transport::Transport;

/// What to do with the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Leave the original running and make a copy.
    Copy,
    /// Stop it at the source, start it at the target, archive the source.
    /// `stop_agents` ends agents that are mid-turn instead of refusing.
    Move { stop_agents: bool },
}

/// One copy or move, as the person asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// The workspace's name on the source.
    pub workspace: String,
    pub source: DaemonId,
    pub target: DaemonId,
    pub kind: Kind,
    /// Where to clone the repository on the target, once the person has
    /// been asked because the target had no copy of it.
    pub clone_into: Option<String>,
}

/// What a finished copy or move left on the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The workspace's name on the target.
    pub workspace: String,
    /// What the target is called.
    pub machine: String,
}

/// Why a copy or move stopped.
#[derive(Debug)]
pub enum Failure {
    /// Agents are still working at the source. Nothing has changed; the
    /// person can choose to stop them.
    AgentsRunning { sessions: usize },
    /// The target has no copy of the repository. Nothing has changed there;
    /// the person can say where to clone it.
    NoRepository { machine: String },
    /// Anything else, as core typed it.
    Stopped(TransferError),
    /// A machine could not be reached at all.
    Daemon(DaemonError),
}

/// A pinned transport as core's wire. A refusal stays a reply, as core
/// expects; a dead connection is an error that still holds the typed
/// [`DaemonError`].
struct Line(Arc<dyn Transport>);

impl Wire for Line {
    fn send(&self, request: ArchcarRequest) -> anyhow::Result<ArchcarResponse> {
        self.0.exchange(request).map_err(anyhow::Error::new)
    }
}

/// What core's address comparison gets: enough to tell two ends apart.
fn address(daemon: &DaemonId) -> String {
    match daemon {
        DaemonId::Local => "local".to_owned(),
        DaemonId::Saved(id) | DaemonId::EnvPinned(id) => id.clone(),
    }
}

/// Run `job` to its end. Blocks; call it inside
/// [`Daemon::run_pinned`](super::Daemon::run_pinned).
///
/// `progress` is filled in as steps finish, and is worth reading after a
/// failure: it says what already exists on each machine. `on_step` hears
/// each step of a move as it starts.
///
/// # Errors
/// [`Failure`], which see.
pub fn run(
    transport: &dyn Transport,
    job: &Job,
    progress: &mut Progress,
    on_step: &mut dyn FnMut(Step),
) -> Result<Done, Failure> {
    let source = transport.pinned(&job.source).map_err(Failure::Daemon)?;
    let target = transport.pinned(&job.target).map_err(Failure::Daemon)?;
    let machine = target.label();
    let (source_line, target_line) = (Line(Arc::clone(&source)), Line(Arc::clone(&target)));
    let source_end = Endpoint {
        label: source.label(),
        address: address(&job.source),
        wire: &source_line,
    };
    let target_end = Endpoint {
        label: machine.clone(),
        address: address(&job.target),
        wire: &target_line,
    };
    let mut observe = |event: Event| {
        if let Event::Step(step) = event {
            on_step(step);
        }
    };
    let workspace = match job.kind {
        Kind::Copy => core::import(
            Import {
                workspace: &job.workspace,
                source: &source_end,
                target: &target_end,
                chat: ChatChoice::Latest,
                name: None,
                branch: None,
                clone_into: job.clone_into.clone(),
            },
            &mut observe,
        )
        .map(|imported| imported.workspace),
        Kind::Move { stop_agents } => core::transfer(
            Transfer {
                workspace: &job.workspace,
                source: &source_end,
                target: &target_end,
                thread_id: None,
                name: None,
                branch: None,
                clone_into: job.clone_into.clone(),
                force: stop_agents,
                pace: Pace::default(),
            },
            progress,
            &mut observe,
        )
        .map(|moved| moved.target_workspace),
    }
    .map_err(|error| failure(error, &machine))?;
    Ok(Done { workspace, machine })
}

fn failure(error: TransferError, machine: &str) -> Failure {
    match error {
        TransferError::LiveSessions { sessions, .. } => Failure::AgentsRunning {
            sessions: sessions.len(),
        },
        TransferError::MissingRepository { .. } => Failure::NoRepository {
            machine: machine.to_owned(),
        },
        TransferError::Wire(error) => match error.downcast::<DaemonError>() {
            Ok(daemon) => Failure::Daemon(daemon),
            Err(other) => Failure::Stopped(TransferError::Wire(other)),
        },
        other => Failure::Stopped(other),
    }
}
