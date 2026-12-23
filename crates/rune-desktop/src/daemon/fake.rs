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
use std::time::Duration;

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRepositorySummary, ArchcarRequest, ArchcarResponse,
    ArchcarWorkspaceSummary,
};
use archductor_core::archductors::Archductor;

use super::directory::Directory;
use super::error::DaemonError;
use super::identity::DaemonId;
use super::machines::Machine;
use super::transport::Transport;

mod machines;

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
    subscriptions: usize,
    unreachable: Option<String>,
    identity: DaemonId,
    self_id: Option<String>,
    delay: Option<Duration>,
    switch_failure: Option<DaemonError>,
    book: machines::Book,
    machines: Vec<Machine>,
    machines_failure: Option<DaemonError>,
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

    /// Close every open event stream, as a daemon restart or a dropped
    /// network connection would. Events pushed meanwhile are lost.
    pub fn drop_streams(&self) {
        self.lock().subscribers.clear();
    }

    /// Change which daemon this is without the app asking, as
    /// `archductor remote use` in a terminal would.
    pub fn set_identity(&self, identity: DaemonId) {
        self.lock().identity = identity;
    }

    /// Make every round trip take this long, or `None` to answer at once.
    pub fn set_delay(&self, delay: Option<Duration>) {
        self.lock().delay = delay;
    }

    /// Make the next attempts to switch machine fail this way, or `None`
    /// to let them through.
    pub fn refuse_switch(&self, failure: Option<DaemonError>) {
        self.lock().switch_failure = failure;
    }

    /// The machines saved on this computer, as the machine switcher lists
    /// them.
    pub fn set_machines(&self, machines: Vec<Machine>) {
        self.lock().machines = machines;
    }

    /// Make reading the saved machines fail this way, or `None` to recover.
    pub fn fail_machines(&self, failure: Option<DaemonError>) {
        self.lock().machines_failure = failure;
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

    /// How many times the event stream has been opened.
    #[must_use]
    pub fn subscriptions(&self) -> usize {
        self.lock().subscriptions
    }
}

impl FakeDaemon {
    /// This fake's own answer, whichever machine is selected.
    fn answer(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        let delay = self.lock().delay;
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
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
            // A daemon with no saved layouts: every workspace screen asks.
            ArchcarRequest::ListLayoutPresets => ArchcarResponse::LayoutPresets {
                presets: Vec::new(),
            },
            other => ArchcarResponse::Error {
                message: format!("the fake daemon has no answer for {other:?}"),
            },
        })
    }

    fn open_stream(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        let mut inner = self.lock();
        if let Some(reason) = &inner.unreachable {
            return Err(DaemonError::Unreachable(reason.clone()));
        }
        let (sender, receiver) = channel();
        inner.subscribers.push(sender);
        inner.subscriptions += 1;
        Ok(receiver)
    }
}

impl Transport for FakeDaemon {
    fn exchange(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        match self.selected_peer() {
            Some(peer) => peer.exchange(request),
            None => self.answer(request),
        }
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        match self.selected_peer() {
            Some(peer) => peer.subscribe(),
            None => self.open_stream(),
        }
    }

    fn identity(&self) -> DaemonId {
        self.lock().identity.clone()
    }

    fn label(&self) -> String {
        match self.identity() {
            DaemonId::Local => crate::strings::connection::THIS_COMPUTER.to_owned(),
            DaemonId::Saved(id) => self.saved_label(&id).unwrap_or_else(|| {
                let inner = self.lock();
                let saved = inner.machines.iter().find(|machine| machine.id == id);
                saved.map_or_else(|| id.clone(), |machine| machine.label.clone())
            }),
            DaemonId::EnvPinned(address) => address,
        }
    }

    fn machines(&self) -> Result<Vec<Machine>, DaemonError> {
        let inner = self.lock();
        match &inner.machines_failure {
            Some(failure) => Err(failure.clone()),
            None => Ok(inner.machines.clone()),
        }
    }

    fn pinned(&self, daemon: &DaemonId) -> Result<Arc<dyn Transport>, DaemonError> {
        Ok(self.wire_to(daemon))
    }

    fn select(&self, daemon: &DaemonId) -> Result<(), DaemonError> {
        let mut inner = self.lock();
        if !inner.identity.can_switch() || !daemon.can_switch() {
            return Err(DaemonError::Pinned);
        }
        if let Some(failure) = &inner.switch_failure {
            return Err(failure.clone());
        }
        inner.identity = daemon.clone();
        Ok(())
    }

    fn directory(&self) -> &dyn Directory {
        self
    }
}
