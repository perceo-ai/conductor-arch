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
use archductor_core::paths::AppPaths;
use archductor_core::service::installed_service_for_endpoint;

use super::bounded::Bounded;
use super::error::{DaemonError, classify};
use super::identity::DaemonId;
use super::limits::Limits;
use super::machines;
use super::transport::Transport;
use crate::strings;

/// Which daemon a [`LiveTransport`] reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// Whatever is selected at the moment of each call.
    Selected,
    /// Always this one.
    Fixed(DaemonId),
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
        };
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
        }
    }

    fn label(&self) -> String {
        match self.identity() {
            DaemonId::Local => strings::connection::THIS_MACHINE.to_owned(),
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
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
