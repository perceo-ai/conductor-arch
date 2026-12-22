//! The real daemon, through core's client. Connection resolution is core's:
//! environment, then the saved remote profile, then this machine's daemon
//! (started on demand). This crate adds no second way to find a daemon.

use std::sync::mpsc::Receiver;

use archductor_core::archcar::client::ArchcarClient;
use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::paths::AppPaths;

use super::identity::DaemonId;
use super::transport::{DaemonError, Transport};
use crate::strings;

pub struct LiveTransport {
    client: ArchcarClient,
    id: DaemonId,
}

impl LiveTransport {
    /// The daemon the CLI and the Electron app would talk to right now.
    #[must_use]
    pub fn from_env() -> Self {
        let paths = AppPaths::from_env();
        let client = ArchcarClient::from_paths(&paths);
        let id = DaemonId::of(&client, &paths);
        Self { client, id }
    }
}

impl Transport for LiveTransport {
    fn send(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        self.client
            .send(request)
            .map_err(|error| DaemonError::Unreachable(format!("{error:#}")))
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        self.client
            .subscribe()
            .map_err(|error| DaemonError::Unreachable(format!("{error:#}")))
    }

    fn label(&self) -> String {
        if self.client.endpoint().is_remote() {
            self.client.endpoint().label()
        } else {
            strings::connection::THIS_MACHINE.to_owned()
        }
    }

    fn id(&self) -> DaemonId {
        self.id.clone()
    }
}
