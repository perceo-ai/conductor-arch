//! The real daemon, through core's client.
//!
//! Finding the daemon is core's job and stays there: the environment pin,
//! then the saved selection, then this computer's daemon, which core starts
//! on demand or waits for when a service manager owns it. The socket path,
//! the Windows endpoint file and the service-unit parsing are all core's.
//!
//! What this adds is freshness. The selection is resolved again for every
//! connection, so `archductor remote use` in a terminal redirects a running
//! app, exactly as it redirects the next CLI command.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use archductor_core::archcar::client::{ArchcarClient, ArchcarEndpoint};
use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::archcar::tailscale;
use archductor_core::paths::AppPaths;
use archductor_core::service::installed_service_for_endpoint;

use super::address::MachineAddress;
use super::bounded::Bounded;
use super::directory::{Directory, Nearby, NewMachine};
use super::error::{DaemonError, classify};
use super::identity::DaemonId;
use super::limits::{DEFAULT_PORT, Limits};
use super::machines::{self, Machines};
use super::transport::Transport;
use crate::strings;

/// Which daemon a [`LiveTransport`] reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// Whatever is selected at the moment of each call.
    Selected,
    /// Always this one.
    Fixed(DaemonId),
    /// A machine that is not saved yet: asked once, to see that it answers.
    Draft(Box<NewMachine>),
}

pub struct LiveTransport {
    paths: AppPaths,
    target: Target,
    verify_timeout: Duration,
    /// The client last used, kept while the endpoint stays the same so
    /// core's health-check cache survives between requests.
    client: Mutex<Option<ArchcarClient>>,
}

impl LiveTransport {
    /// The daemon the CLI would talk to right now, followed as it changes.
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(AppPaths::from_env(), Target::Selected)
    }

    /// This computer's daemon for `paths`, whatever is selected.
    #[must_use]
    pub fn local(paths: AppPaths) -> Self {
        Self::new(paths, Target::Fixed(DaemonId::Local))
    }

    const fn new(paths: AppPaths, target: Target) -> Self {
        Self {
            paths,
            target,
            verify_timeout: Limits::LIVE.request_timeout,
            client: Mutex::new(None),
        }
    }

    /// Core's client for the daemon this wire reaches now.
    fn client(&self) -> Result<ArchcarClient, DaemonError> {
        let fresh = match &self.target {
            Target::Fixed(DaemonId::Local) => ArchcarClient::local(&self.paths),
            Target::Fixed(DaemonId::Saved(id)) => machines::client_for(&self.paths, id)?,
            Target::Selected | Target::Fixed(DaemonId::EnvPinned(_)) => {
                ArchcarClient::from_paths(&self.paths)
            }
            Target::Draft(machine) => match &machine.address {
                MachineAddress::Tcp { .. } => {
                    ArchcarClient::remote(machine.address.to_string(), machine.token.trim())
                }
                MachineAddress::Ssh(target) => ArchcarClient::ssh(target.clone()),
            },
        };
        // Whoever started the app, the person uses it.
        let fresh = fresh.from_agent(false);
        let mut kept = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        match kept.as_ref() {
            Some(client) if client.endpoint() == fresh.endpoint() => Ok(client.clone()),
            _ => {
                *kept = Some(fresh.clone());
                Ok(fresh)
            }
        }
    }
}

/// Type a failure from core, and log the detail the person is not shown.
fn failure(client: &ArchcarClient, error: &anyhow::Error) -> DaemonError {
    let service_owned = match client.endpoint() {
        ArchcarEndpoint::Local(path) => installed_service_for_endpoint(path).is_some(),
        ArchcarEndpoint::Remote { .. } | ArchcarEndpoint::Ssh(_) => false,
    };
    let typed = classify(error, client.endpoint(), service_owned);
    tracing::warn!(endpoint = %client.endpoint().label(), error = %format!("{error:#}"), kind = ?typed, "daemon call failed");
    typed
}

impl Transport for LiveTransport {
    fn exchange(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        let client = self.client()?;
        client
            .send(request)
            .map_err(|error| failure(&client, &error))
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        let client = self.client()?;
        client.subscribe().map_err(|error| failure(&client, &error))
    }

    fn identity(&self) -> DaemonId {
        match &self.target {
            Target::Selected => machines::selected(&self.paths, machines::env_pin().as_deref()),
            Target::Fixed(daemon) => daemon.clone(),
            // Not a saved machine yet, so the address is all there is.
            Target::Draft(machine) => DaemonId::EnvPinned(machine.address.to_string()),
        }
    }

    fn label(&self) -> String {
        match self.identity() {
            DaemonId::Local => strings::connection::THIS_COMPUTER.to_owned(),
            DaemonId::Saved(id) => machines::label_of(&self.paths, &id).unwrap_or(id),
            DaemonId::EnvPinned(address) => address,
        }
    }

    fn machines(&self) -> Result<Vec<machines::Machine>, DaemonError> {
        machines::list(&self.paths).map(|machines| machines.saved)
    }

    fn pinned(&self, daemon: &DaemonId) -> Result<Arc<dyn Transport>, DaemonError> {
        let wire = Self::new(self.paths.clone(), Target::Fixed(daemon.clone()));
        wire.client()?;
        Ok(Arc::new(wire))
    }

    fn select(&self, daemon: &DaemonId) -> Result<(), DaemonError> {
        machines::activate(&self.paths, daemon, |_| {
            // Proof the target answers. The reply holds that machine's
            // token, so it is dropped here and goes no further.
            Bounded::new(self.pinned(daemon)?, self.verify_timeout)
                .send(ArchcarRequest::GetRemoteAccess)
                .map(drop)
        })
    }

    fn directory(&self) -> &dyn Directory {
        self
    }
}

impl Directory for LiveTransport {
    fn machines(&self) -> Result<Machines, DaemonError> {
        machines::list(&self.paths)
    }

    fn add(&self, machine: &NewMachine) -> Result<String, DaemonError> {
        if machines::env_pin().is_some() {
            return Err(DaemonError::Pinned);
        }
        if machine.address.needs_token() && machine.token.trim().is_empty() {
            return Err(DaemonError::Invalid(strings::connection::TOKEN_NEEDED));
        }
        // Proof the machine answers and accepts the token, before anything
        // is written. The reply holds that machine's token; it is dropped.
        let draft = Self::new(self.paths.clone(), Target::Draft(Box::new(machine.clone())));
        Bounded::new(Arc::new(draft), self.verify_timeout).send(ArchcarRequest::GetRemoteAccess)?;
        let name = Some(machine.name.trim()).filter(|name| !name.is_empty());
        machines::save(&self.paths, name, &machine.address, machine.token.trim())
    }

    fn forget(&self, id: &str) -> Result<(), DaemonError> {
        machines::forget(&self.paths, id)
    }

    fn rename(&self, id: &str, name: &str) -> Result<(), DaemonError> {
        machines::rename(&self.paths, id, name)
    }

    fn nearby(&self) -> Result<Vec<Nearby>, DaemonError> {
        let saved: Vec<String> = machines::list(&self.paths)?
            .saved
            .into_iter()
            .map(|machine| machine.address)
            .collect();
        // No Tailscale on this computer, or it is signed out: nothing to
        // suggest. The person can still type an address.
        let peers = tailscale::discover(Some(DEFAULT_PORT), &saved).unwrap_or_else(|error| {
            tracing::debug!(error = %format!("{error:#}"), "no machines found nearby");
            Vec::new()
        });
        Ok(peers
            .into_iter()
            .map(|peer| Nearby {
                name: peer.host_name,
                address: peer.suggested_address,
                needs_token: peer.needs_token,
                saved: peer.saved,
            })
            .collect())
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

#[cfg(test)]
mod machines_tests;
