//! The handle screens use to reach the daemon without blocking the window.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{AppHandle, Tx};

use super::transport::{DaemonError, Transport};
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

/// Cheap to clone. Every clone talks to the same daemon.
#[derive(Clone)]
pub struct Daemon {
    transport: Arc<dyn Transport>,
    ui: AppHandle<AppState>,
    execution: Execution,
}

impl Daemon {
    #[must_use]
    pub fn new(
        transport: Arc<dyn Transport>,
        ui: AppHandle<AppState>,
        execution: Execution,
    ) -> Self {
        Self {
            transport,
            ui,
            execution,
        }
    }

    /// What to call this daemon in the UI.
    #[must_use]
    pub fn label(&self) -> String {
        self.transport.label()
    }

    pub(super) fn transport(&self) -> Arc<dyn Transport> {
        Arc::clone(&self.transport)
    }

    /// Queue a state change from any thread. It runs on the UI thread, in
    /// order, before the next frame.
    pub fn apply(&self, change: impl FnOnce(&mut AppState) + Send + 'static) {
        self.ui.update(move |state: &mut AppState, tx: &mut Tx| {
            change(state);
            // The change may have queued work for `Screen::on_poll`; without
            // this an idle window would not run it until the next input.
            tx.request_poll();
        });
    }

    /// Send one request and hand the answer to `apply` on the UI thread.
    ///
    /// `apply` always runs, exactly once, after this call returns: with the
    /// response, or with the reason there is none. Unwrap the variant you
    /// expect with [`expect_response!`](crate::expect_response).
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
    pub fn run<T: Send + 'static>(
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
        match self.execution {
            Execution::Inline => job(),
            Execution::Threaded => spawn_or_run(job),
        }
    }
}

/// Run `job` on a pool thread. If the OS will not give us one, run it here:
/// a slow frame is better than a request that never answers.
fn spawn_or_run(job: impl FnOnce() + Send + 'static) {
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
