//! A daemon that lives in the test: canned answers, a record of what was
//! asked, and events pushed on demand. No socket, no process, no SQLite.
//!
//! ```ignore
//! let daemon = FakeDaemon::new();
//! daemon.set_inventory(fixtures::inventory());
//! daemon.respond(|request| match request {
//!     ArchcarRequest::ListWorkspaceTimeline { .. } => Some(timeline_response()),
//!     _ => None,
//! });
//! ```

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRepositorySummary, ArchcarRequest, ArchcarResponse,
    ArchcarWorkspaceSummary,
};
use archductor_core::archductors::Archductor;

use super::identity::DaemonId;
use super::transport::{DaemonError, Transport};

type Responder = Box<dyn Fn(&ArchcarRequest) -> Option<ArchcarResponse> + Send>;

/// The lists the fake serves for the inventory requests.
#[derive(Debug, Clone, Default)]
pub struct FakeInventory {
    pub repositories: Vec<ArchcarRepositorySummary>,
    pub workspaces: Vec<ArchcarWorkspaceSummary>,
    pub archductors: Vec<Archductor>,
}

#[derive(Default)]
struct Inner {
    inventory: FakeInventory,
    responders: Vec<Responder>,
    requests: Vec<ArchcarRequest>,
    subscribers: Vec<Sender<ArchcarEvent>>,
    unreachable: Option<String>,
    id: DaemonId,
    self_id: Option<String>,
}

/// Cheap to clone; clones share one daemon.
#[derive(Clone, Default)]
pub struct FakeDaemon {
    inner: Arc<Mutex<Inner>>,
}

impl FakeDaemon {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A fake already serving `inventory`.
    #[must_use]
    pub fn with_inventory(inventory: FakeInventory) -> Self {
        let daemon = Self::new();
        daemon.set_inventory(inventory);
        daemon
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panicking test thread must not hide its own failure behind a
        // poisoned-lock panic in the next assertion.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replace what the inventory requests answer. Does not announce the
    /// change; push `ArchcarEvent::InventoryChanged` to do that.
    pub fn set_inventory(&self, inventory: FakeInventory) {
        self.lock().inventory = inventory;
    }

    /// Edit the inventory in place.
    pub fn update_inventory(&self, edit: impl FnOnce(&mut FakeInventory)) {
        edit(&mut self.lock().inventory);
    }

    /// Answer requests the built-in inventory handling does not cover. The
    /// newest responder is asked first; returning `None` passes the request on.
    pub fn respond(
        &self,
        responder: impl Fn(&ArchcarRequest) -> Option<ArchcarResponse> + Send + 'static,
    ) {
        self.lock().responders.push(Box::new(responder));
    }

    /// Deliver an event to every open subscription.
    pub fn push_event(&self, event: &ArchcarEvent) {
        self.lock()
            .subscribers
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }

    /// Make every call fail as if the daemon were down, or `None` to recover.
    pub fn set_unreachable(&self, reason: Option<&str>) {
        self.lock().unreachable = reason.map(str::to_owned);
    }

    /// Pose as another daemon. A fake is the local one until told otherwise.
    pub fn set_id(&self, id: DaemonId) {
        self.lock().id = id;
    }

    /// Report this as the daemon's own id for itself. A fake reports none,
    /// like a daemon too old to have one, until told otherwise.
    pub fn set_self_id(&self, self_id: Option<&str>) {
        self.lock().self_id = self_id.map(str::to_owned);
    }

    /// Every request received so far, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<ArchcarRequest> {
        self.lock().requests.clone()
    }

    /// How many open event subscriptions there are.
    #[must_use]
    pub fn subscriber_count(&self) -> usize {
        self.lock().subscribers.len()
    }
}

impl Transport for FakeDaemon {
    fn send(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        let mut inner = self.lock();
        inner.requests.push(request.clone());
        if let Some(reason) = &inner.unreachable {
            return Err(DaemonError::Unreachable(reason.clone()));
        }
        if let Some(response) = inner
            .responders
            .iter()
            .rev()
            .find_map(|responder| responder(&request))
        {
            return Ok(response);
        }
        Ok(match request {
            ArchcarRequest::ListRepositories => ArchcarResponse::Repositories {
                repositories: inner.inventory.repositories.clone(),
                daemon_self_id: inner.self_id.clone(),
            },
            ArchcarRequest::ListWorkspaces => ArchcarResponse::Workspaces {
                workspaces: inner.inventory.workspaces.clone(),
            },
            ArchcarRequest::ListArchductors {} => ArchcarResponse::Archductors {
                archductors: inner.inventory.archductors.clone(),
            },
            other => ArchcarResponse::Error {
                message: format!("the fake daemon has no answer for {other:?}"),
            },
        })
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        let mut inner = self.lock();
        if let Some(reason) = &inner.unreachable {
            return Err(DaemonError::Unreachable(reason.clone()));
        }
        let (sender, receiver) = channel();
        inner.subscribers.push(sender);
        Ok(receiver)
    }

    fn label(&self) -> String {
        crate::strings::connection::THIS_MACHINE.to_owned()
    }

    fn id(&self) -> DaemonId {
        self.lock().id.clone()
    }
}
