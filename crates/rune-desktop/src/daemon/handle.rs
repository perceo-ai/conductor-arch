//! The handle screens use to reach the daemon without blocking the window.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{AppHandle, Tx};

use super::error::DaemonError;
use super::identity::{DaemonId, Epoch, Selection};
use super::transport::Transport;
use crate::state::AppState;

/// Where the blocking half of a daemon call runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Execution {
    /// On a worker thread: the running app.
    Threaded,
    /// Right away, on the caller's thread: tests and headless renders, where
    /// the fake daemon answers at once and the order must be repeatable.
    Inline,
}

/// The selection as the UI knows it, with the name to show for it.
#[derive(Debug, Clone, Default)]
struct Current {
    selection: Selection,
    label: String,
}

/// Calls a test holds back, oldest first, while it has asked to: `None`
/// runs each call as `Execution` says.
#[cfg(test)]
type Parked = Arc<Mutex<Option<Vec<Box<dyn FnOnce() + Send>>>>>;

/// Cheap to clone. Every clone talks to the same daemon and shares one
/// record of which daemon that is.
#[derive(Clone)]
pub struct Daemon {
    transport: Arc<dyn Transport>,
    ui: AppHandle<AppState>,
    execution: Execution,
    current: Arc<Mutex<Current>>,
    #[cfg(test)]
    parked: Parked,
}

impl Daemon {
    #[must_use]
    pub fn new(
        transport: Arc<dyn Transport>,
        ui: AppHandle<AppState>,
        execution: Execution,
    ) -> Self {
        let current = Current {
            selection: Selection::new(transport.identity()),
            label: transport.label(),
        };
        Self {
            transport,
            ui,
            execution,
            current: Arc::new(Mutex::new(current)),
            #[cfg(test)]
            parked: Parked::default(),
        }
    }

    /// Hold every call from now on until the test releases it, so frames
    /// can run while an answer is still on its way, as they do on a thread.
    #[cfg(test)]
    pub(crate) fn park(&self) {
        self.parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(Vec::new);
    }

    /// Run the newest call held back; its answer lands before the next
    /// frame. Returns whether there was one.
    #[cfg(test)]
    pub(crate) fn release_newest(&self) -> bool {
        let job = self
            .parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .and_then(Vec::pop);
        job.map(|job| job()).is_some()
    }

    /// Run the oldest call held back: the one a burst of requests sent
    /// first. Returns whether there was one.
    #[cfg(test)]
    pub(crate) fn release_oldest(&self) -> bool {
        let job = {
            let mut parked = self.parked.lock().unwrap_or_else(PoisonError::into_inner);
            parked
                .as_mut()
                .and_then(|parked| (!parked.is_empty()).then(|| parked.remove(0)))
        };
        job.map(|job| job()).is_some()
    }

    fn current(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Which daemon the app is showing. Key anything that belongs to one
    /// machine (a cache, saved view state) by this.
    #[must_use]
    pub fn identity(&self) -> DaemonId {
        self.current().selection.daemon.clone()
    }

    /// What to call that daemon in the UI.
    #[must_use]
    pub fn label(&self) -> String {
        self.current().label.clone()
    }

    /// Moves every time the app switches daemon.
    #[must_use]
    pub fn epoch(&self) -> Epoch {
        self.current().selection.epoch
    }

    /// Record that the app now shows `daemon`. Returns whether that is a
    /// switch; a switch starts a new epoch, which drops every answer still
    /// in flight. Only `update` calls this.
    pub(crate) fn adopt(&self, daemon: DaemonId, label: String) -> bool {
        let mut current = self.current();
        current.label = label;
        current.selection.adopt(daemon)
    }

    /// Whether this daemon runs on another machine, so paths it names are
    /// not paths on this computer.
    #[must_use]
    pub fn is_remote(&self) -> bool {
        !self.identity().is_local()
    }

    pub(super) fn transport(&self) -> Arc<dyn Transport> {
        Arc::clone(&self.transport)
    }

    /// Queue a state change from any thread. It runs on the UI thread, in
    /// order, before the next frame.
    pub fn apply(&self, change: impl FnOnce(&mut AppState) + Send + 'static) {
        self.ui.update(move |state: &mut AppState, tx: &mut Tx| {
            change(state);
            // The change may have queued work for `Screen::on_tick`; without
            // this an idle window would not run it until the next input.
            tx.request_poll();
        });
    }

    /// Send one request and hand the answer to `apply` on the UI thread.
    ///
    /// `apply` always runs, exactly once, after this call returns: with the
    /// response, or with the reason there is none. A refusal is already an
    /// `Err`. Unwrap the variant you expect with
    /// [`expect_response!`](crate::expect_response).
    pub fn request(
        &self,
        request: ArchcarRequest,
        apply: impl FnOnce(&mut AppState, Result<ArchcarResponse, DaemonError>) + Send + 'static,
    ) {
        self.run(move |transport| transport.send(request), apply);
    }

    /// Do several round trips as one job: `work` runs off the UI thread and
    /// `apply` gets what it returned. Use this when a screen needs more than
    /// one answer before it can draw.
    ///
    /// If the app switched daemon while `work` ran, its result describes the
    /// machine the app left: it is dropped and `apply` gets
    /// [`DaemonError::Superseded`] instead. Treat that as "nothing happened".
    pub fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn Transport) -> Result<T, DaemonError> + Send + 'static,
        apply: impl FnOnce(&mut AppState, Result<T, DaemonError>) + Send + 'static,
    ) {
        let started = self.epoch();
        self.run_pinned(work, move |state, outcome| {
            let current = state.daemon.epoch() == started;
            apply(
                state,
                if current {
                    outcome
                } else {
                    Err(DaemonError::Superseded)
                },
            );
        });
    }

    /// Like [`Daemon::run`], for work that names its own machines with
    /// [`Transport::pinned`] and so means the same thing whichever machine
    /// the app shows by the time it ends: copying or moving a workspace
    /// between two of them. `apply` always gets what `work` returned, and
    /// must not assume the screen that started it is still there.
    pub fn run_pinned<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn Transport) -> T + Send + 'static,
        apply: impl FnOnce(&mut AppState, T) + Send + 'static,
    ) {
        let transport = self.transport();
        let ui = self.clone();
        let job = move || {
            let outcome = work(transport.as_ref());
            ui.apply(move |state| apply(state, outcome));
        };
        #[cfg(test)]
        if let Some(parked) = self
            .parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            parked.push(Box::new(job));
            return;
        }
        match self.execution {
            Execution::Inline => job(),
            Execution::Threaded => spawn_or_run(job),
        }
    }
}

/// Run `job` on a pool thread. If the OS will not give us one, run it here:
/// a slow frame is better than a request that never answers.
pub(crate) fn spawn_or_run(job: impl FnOnce() + Send + 'static) {
    let slot = Arc::new(Mutex::new(Some(job)));
    let take = |slot: &Mutex<Option<_>>| slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    let worker_slot = Arc::clone(&slot);
    let spawned = rune::task::spawn("archductor daemon call", move || {
        if let Some(job) = take(&worker_slot) {
            job();
        }
    });
    if spawned.is_err()
        && let Some(job) = take(&slot)
    {
        job();
    }
}
