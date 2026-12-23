//! The request bound: no round trip may outlast it, on any transport.
//!
//! Core's client times out socket reads, but not a TCP connect to a host
//! that never answers, nor an `ssh` child, and it retries some requests
//! after a timeout. This wrapper is the single, hard bound the UI sees.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::directory::Directory;
use super::error::DaemonError;
use super::identity::DaemonId;
use super::machines::Machine;
use super::transport::Transport;

/// A transport whose round trips give up after `timeout`.
pub struct Bounded {
    inner: Arc<dyn Transport>,
    timeout: Duration,
}

impl Bounded {
    #[must_use]
    pub fn new(inner: Arc<dyn Transport>, timeout: Duration) -> Self {
        Self { inner, timeout }
    }
}

impl Transport for Bounded {
    fn exchange(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        let (answer, waiting) = channel();
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("archductor daemon request".to_owned())
            .spawn(move || {
                // Nobody is waiting after a timeout; the late answer is dropped.
                let _ = answer.send(inner.exchange(request));
            });
        if let Err(error) = spawned {
            return Err(DaemonError::Unreachable(error.to_string()));
        }
        match waiting.recv_timeout(self.timeout) {
            Ok(outcome) => outcome,
            Err(RecvTimeoutError::Timeout) => Err(DaemonError::TimedOut),
            Err(RecvTimeoutError::Disconnected) => Err(DaemonError::Unreachable(
                "the request thread stopped".to_owned(),
            )),
        }
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        self.inner.subscribe()
    }

    fn identity(&self) -> DaemonId {
        self.inner.identity()
    }

    fn label(&self) -> String {
        self.inner.label()
    }

    fn machines(&self) -> Result<Vec<Machine>, DaemonError> {
        self.inner.machines()
    }

    fn pinned(&self, daemon: &DaemonId) -> Result<Arc<dyn Transport>, DaemonError> {
        let inner = self.inner.pinned(daemon)?;
        Ok(Arc::new(Self::new(inner, self.timeout)))
    }

    fn select(&self, daemon: &DaemonId) -> Result<(), DaemonError> {
        self.inner.select(daemon)
    }

    fn directory(&self) -> &dyn Directory {
        self.inner.directory()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::fake::FakeDaemon;

    const SHORT: Duration = Duration::from_millis(40);

    #[test]
    fn a_request_that_outlasts_the_bound_times_out() {
        let daemon = FakeDaemon::new();
        daemon.set_delay(Some(SHORT * 10));
        let bounded = Bounded::new(Arc::new(daemon), SHORT);
        let started = std::time::Instant::now();
        assert_eq!(
            bounded.send(ArchcarRequest::ListWorkspaces),
            Err(DaemonError::TimedOut)
        );
        assert!(started.elapsed() < SHORT * 8, "gave up at the bound");
    }

    #[test]
    fn a_prompt_answer_passes_through_and_a_refusal_is_an_error() {
        let daemon = FakeDaemon::new();
        let bounded = Bounded::new(Arc::new(daemon), Duration::from_secs(5));
        assert!(matches!(
            bounded.send(ArchcarRequest::ListWorkspaces),
            Ok(ArchcarResponse::Workspaces { .. })
        ));
        assert!(matches!(
            bounded.send(ArchcarRequest::GetRemoteAccess),
            Err(DaemonError::Refused(_))
        ));
    }

    #[test]
    fn a_pinned_wire_keeps_the_bound() {
        let daemon = FakeDaemon::new();
        daemon.set_delay(Some(SHORT * 10));
        let bounded = Bounded::new(Arc::new(daemon), SHORT);
        let pinned = bounded.pinned(&DaemonId::Local).unwrap();
        assert_eq!(
            pinned.send(ArchcarRequest::ListWorkspaces),
            Err(DaemonError::TimedOut)
        );
    }
}
