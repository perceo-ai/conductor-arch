//! Saved machines: the other daemons this computer knows how to reach, and
//! which one is selected.
//!
//! The list and the selection live in files core owns and the CLI shares
//! (`archductor remote ...`). Everything here goes through core's functions,
//! so the two can never disagree about the format or about what is selected.
//! Access tokens go in and are never handed back out.

use archductor_core::archcar::client::ArchcarClient;
use archductor_core::archcar::remote::{self, ClientProfile, ClientsFile};
use archductor_core::paths::AppPaths;

use super::address::MachineAddress;
use super::error::DaemonError;
use super::identity::DaemonId;
use crate::strings::connection as copy;

/// One saved machine, without its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub label: String,
    /// The address as saved, for display.
    pub address: String,
    /// The address taken apart, when it is one this build can use.
    pub parsed: Option<MachineAddress>,
}

/// The saved machines and the selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machines {
    pub selected: DaemonId,
    pub saved: Vec<Machine>,
}

/// The address the environment pins every connection to, if it does.
#[must_use]
pub fn env_pin() -> Option<String> {
    std::env::var(remote::REMOTE_ENV)
        .ok()
        .map(|address| address.trim().to_owned())
        .filter(|address| !address.is_empty())
}

/// Which daemon a connection opened now would reach, given the environment
/// pin: the pin first, then the selected saved machine, then this computer.
#[must_use]
pub fn selected(paths: &AppPaths, pin: Option<&str>) -> DaemonId {
    if let Some(address) = pin {
        return DaemonId::EnvPinned(address.to_owned());
    }
    remote::load_clients(paths)
        .ok()
        .and_then(|file| file.active_id)
        .map_or(DaemonId::Local, DaemonId::Saved)
}

/// # Errors
/// [`DaemonError::Storage`] when the saved-machines file cannot be read. A
/// damaged file is reported, never treated as empty.
pub fn list(paths: &AppPaths) -> Result<Machines, DaemonError> {
    let file = load(paths)?;
    Ok(Machines {
        selected: selected(paths, env_pin().as_deref()),
        saved: file.clients.iter().map(summary).collect(),
    })
}

/// Save a machine, or refresh the token of one already saved at this
/// address. Does not select it. Returns its id.
///
/// # Errors
/// [`DaemonError::Invalid`] when a network address comes without a token.
pub fn save(
    paths: &AppPaths,
    label: Option<&str>,
    address: &MachineAddress,
    token: &str,
) -> Result<String, DaemonError> {
    if address.needs_token() && token.trim().is_empty() {
        return Err(DaemonError::Invalid(copy::TOKEN_NEEDED));
    }
    let mut file = load(paths)?;
    let id = file.upsert(label, &address.to_string(), token);
    store(paths, &file)?;
    Ok(id)
}

/// Select `daemon` for this app and the CLI. `verify` must show the target
/// answers before anything is written, so a failed switch changes nothing.
/// Going back to this computer needs no proof.
///
/// # Errors
/// [`DaemonError::Pinned`] under an environment pin,
/// [`DaemonError::UnknownMachine`] for an id that is not saved, and
/// whatever `verify` failed with.
pub fn activate(
    paths: &AppPaths,
    daemon: &DaemonId,
    verify: impl FnOnce(&ClientProfile) -> Result<(), DaemonError>,
) -> Result<(), DaemonError> {
    if env_pin().is_some() {
        return Err(DaemonError::Pinned);
    }
    let mut file = load(paths)?;
    file.active_id = match daemon {
        DaemonId::Local => None,
        DaemonId::Saved(id) => {
            verify(profile(&file, id)?)?;
            Some(id.clone())
        }
        DaemonId::EnvPinned(_) => return Err(DaemonError::Pinned),
    };
    store(paths, &file)
}

/// # Errors
/// [`DaemonError::Invalid`] for a blank name and
/// [`DaemonError::UnknownMachine`] for an id that is not saved.
pub fn rename(paths: &AppPaths, id: &str, label: &str) -> Result<(), DaemonError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(DaemonError::Invalid(copy::NAME_NEEDED));
    }
    let mut file = load(paths)?;
    let machine = file
        .clients
        .iter_mut()
        .find(|client| client.id == id)
        .ok_or(DaemonError::UnknownMachine)?;
    label.clone_into(&mut machine.label);
    store(paths, &file)
}

/// Forget a saved machine. If it was selected, this computer is selected.
///
/// # Errors
/// [`DaemonError::UnknownMachine`] for an id that is not saved.
pub fn forget(paths: &AppPaths, id: &str) -> Result<(), DaemonError> {
    let mut file = load(paths)?;
    profile(&file, id)?;
    file.remove(id);
    store(paths, &file)
}

/// Core's client for one saved machine, whatever is selected.
pub(super) fn client_for(paths: &AppPaths, id: &str) -> Result<ArchcarClient, DaemonError> {
    let file = load(paths)?;
    ArchcarClient::from_saved_client(profile(&file, id)?)
        .map_err(|error| DaemonError::Storage(format!("{error:#}")))
}

/// The saved name of `id`, when there is one.
pub(super) fn label_of(paths: &AppPaths, id: &str) -> Option<String> {
    let file = load(paths).ok()?;
    profile(&file, id).ok().map(|client| client.label.clone())
}

fn profile<'a>(file: &'a ClientsFile, id: &str) -> Result<&'a ClientProfile, DaemonError> {
    file.clients
        .iter()
        .find(|client| client.id == id)
        .ok_or(DaemonError::UnknownMachine)
}

fn summary(client: &ClientProfile) -> Machine {
    Machine {
        id: client.id.clone(),
        label: client.label.clone(),
        address: client.address.clone(),
        parsed: MachineAddress::parse(&client.address).ok(),
    }
}

fn load(paths: &AppPaths) -> Result<ClientsFile, DaemonError> {
    remote::load_clients(paths).map_err(|error| DaemonError::Storage(format!("{error:#}")))
}

fn store(paths: &AppPaths, file: &ClientsFile) -> Result<(), DaemonError> {
    remote::save_clients(paths, file).map_err(|error| DaemonError::Storage(format!("{error:#}")))
}

#[cfg(test)]
mod tests;
