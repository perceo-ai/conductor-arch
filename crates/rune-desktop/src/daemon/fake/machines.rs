//! The fake's saved machines, and the other fakes behind them.
//!
//! A test that needs two machines makes two fakes and saves one in the
//! other: `home.save_machine("devbox", "Devbox", "devbox:7420", &devbox)`.
//! From then on `home` answers as whichever machine is selected, and a wire
//! pinned to either one reaches that one, as the live transport does.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::FakeDaemon;
use crate::daemon::directory::{Directory, Nearby, NewMachine};
use crate::daemon::machines::{Machine, Machines};
use crate::daemon::{DaemonError, DaemonId, MachineAddress, Transport};
use crate::strings;

/// What the fake knows about other machines.
#[derive(Default)]
pub(super) struct Book {
    saved: Vec<(Machine, Option<FakeDaemon>)>,
    nearby: Vec<Nearby>,
    /// What the next machine added answers with instead of being saved.
    add_failure: Option<DaemonError>,
}

impl Book {
    fn behind(&self, id: &str) -> Option<FakeDaemon> {
        self.saved
            .iter()
            .find(|(machine, _)| machine.id == id)
            .and_then(|(_, daemon)| daemon.clone())
    }

    fn label(&self, id: &str) -> Option<String> {
        self.saved
            .iter()
            .find(|(machine, _)| machine.id == id)
            .map(|(machine, _)| machine.label.clone())
    }

    fn has_peers(&self) -> bool {
        self.saved.iter().any(|(_, daemon)| daemon.is_some())
    }
}

fn machine(id: &str, label: &str, address: &str) -> Machine {
    Machine {
        id: id.to_owned(),
        label: label.to_owned(),
        address: address.to_owned(),
        parsed: MachineAddress::parse(address).ok(),
    }
}

impl FakeDaemon {
    /// Save a machine whose answers come from `daemon`.
    pub fn save_machine(&self, id: &str, label: &str, address: &str, daemon: &Self) {
        self.lock()
            .book
            .saved
            .push((machine(id, label, address), Some(daemon.clone())));
    }

    /// What looking for machines nearby finds.
    pub fn set_nearby(&self, nearby: Vec<Nearby>) {
        self.lock().book.nearby = nearby;
    }

    /// Make the next machines added fail this way instead of being saved,
    /// or `None` to let them through.
    pub fn refuse_new_machines(&self, failure: Option<DaemonError>) {
        self.lock().book.add_failure = failure;
    }

    /// The fake that answers for the selected machine, when it is a saved
    /// one with a fake of its own.
    pub(super) fn selected_peer(&self) -> Option<Self> {
        let inner = self.lock();
        match &inner.identity {
            DaemonId::Saved(id) => inner.book.behind(id),
            DaemonId::Local | DaemonId::EnvPinned(_) => None,
        }
    }

    pub(super) fn saved_label(&self, id: &str) -> Option<String> {
        self.lock().book.label(id)
    }

    /// A wire to `daemon` whatever is selected. With no second fake saved,
    /// the fake is every machine at once and the wire reaches itself.
    pub(super) fn wire_to(&self, daemon: &DaemonId) -> Arc<dyn Transport> {
        let inner = self.lock();
        let pinned = |answers: Self, label: String| -> Arc<dyn Transport> {
            Arc::new(Pinned {
                answers,
                owner: self.clone(),
                daemon: daemon.clone(),
                label,
            })
        };
        match daemon {
            DaemonId::Saved(id) => match inner.book.behind(id) {
                Some(peer) => pinned(peer, inner.book.label(id).unwrap_or_else(|| id.clone())),
                None => Arc::new(self.clone()),
            },
            DaemonId::Local if inner.book.has_peers() => {
                pinned(self.clone(), strings::connection::THIS_COMPUTER.to_owned())
            }
            DaemonId::Local | DaemonId::EnvPinned(_) => Arc::new(self.clone()),
        }
    }
}

impl Directory for FakeDaemon {
    fn machines(&self) -> Result<Machines, DaemonError> {
        let inner = self.lock();
        if let Some(failure) = &inner.machines_failure {
            return Err(failure.clone());
        }
        Ok(Machines {
            selected: inner.identity.clone(),
            saved: inner
                .book
                .saved
                .iter()
                .map(|(machine, _)| machine.clone())
                .collect(),
        })
    }

    fn add(&self, new: &NewMachine) -> Result<String, DaemonError> {
        let mut inner = self.lock();
        if !inner.identity.can_switch() {
            return Err(DaemonError::Pinned);
        }
        if new.address.needs_token() && new.token.trim().is_empty() {
            return Err(DaemonError::Invalid(strings::connection::TOKEN_NEEDED));
        }
        if let Some(failure) = &inner.book.add_failure {
            return Err(failure.clone());
        }
        let address = new.address.to_string();
        let label = match new.name.trim() {
            "" => address.as_str(),
            name => name,
        };
        let id = label.to_lowercase().replace(' ', "-");
        inner.book.saved.push((machine(&id, label, &address), None));
        Ok(id)
    }

    fn forget(&self, id: &str) -> Result<(), DaemonError> {
        let mut inner = self.lock();
        let before = inner.book.saved.len();
        inner.book.saved.retain(|(machine, _)| machine.id != id);
        if inner.book.saved.len() == before {
            return Err(DaemonError::UnknownMachine);
        }
        if inner.identity == DaemonId::Saved(id.to_owned()) {
            inner.identity = DaemonId::Local;
        }
        Ok(())
    }

    fn rename(&self, id: &str, name: &str) -> Result<(), DaemonError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DaemonError::Invalid(strings::connection::NAME_NEEDED));
        }
        let mut inner = self.lock();
        let saved = inner
            .book
            .saved
            .iter_mut()
            .find(|(machine, _)| machine.id == id);
        let (machine, _) = saved.ok_or(DaemonError::UnknownMachine)?;
        name.clone_into(&mut machine.label);
        Ok(())
    }

    fn nearby(&self) -> Result<Vec<Nearby>, DaemonError> {
        Ok(self.lock().book.nearby.clone())
    }
}

/// One machine's fake, whatever machine is selected on the fake that handed
/// this out.
struct Pinned {
    /// The fake whose own answers this wire reaches.
    answers: FakeDaemon,
    /// The fake that keeps the saved machines and the selection.
    owner: FakeDaemon,
    daemon: DaemonId,
    label: String,
}

impl Transport for Pinned {
    fn exchange(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        self.answers.answer(request)
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        self.answers.open_stream()
    }

    fn identity(&self) -> DaemonId {
        self.daemon.clone()
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn pinned(&self, daemon: &DaemonId) -> Result<Arc<dyn Transport>, DaemonError> {
        self.owner.pinned(daemon)
    }

    fn select(&self, daemon: &DaemonId) -> Result<(), DaemonError> {
        self.owner.select(daemon)
    }

    fn directory(&self) -> &dyn Directory {
        &self.owner
    }
}
