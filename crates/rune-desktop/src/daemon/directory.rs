//! The saved machines, as the app changes them: list, add, forget, and look
//! for more nearby.
//!
//! A [`Transport`](super::Transport) hands out its [`Directory`]. The live
//! one reads and writes the files the CLI shares (`archductor remote ...`)
//! through [`super::machines`]; the fake keeps a list in memory.

use std::fmt;

use super::address::MachineAddress;
use super::error::DaemonError;
use super::machines::Machines;

/// A machine the person asked to add.
#[derive(Clone, PartialEq, Eq)]
pub struct NewMachine {
    /// What to call it. Blank means "name it after its address".
    pub name: String,
    pub address: MachineAddress,
    /// The machine's access token. Blank for an SSH address, which needs
    /// none.
    pub token: String,
}

/// The token never reaches a log.
impl fmt::Debug for NewMachine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewMachine")
            .field("name", &self.name)
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// A machine found on the person's private network that runs Archductor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nearby {
    pub name: String,
    /// The address to add it by.
    pub address: String,
    /// Whether that address still needs the machine's access token.
    pub needs_token: bool,
    /// Whether a saved machine already points at it.
    pub saved: bool,
}

/// The saved machines. Every call blocks (files, and for `add` and `nearby`
/// the network), so make them inside [`Daemon::run`](super::Daemon::run).
pub trait Directory: Send + Sync {
    /// # Errors
    /// [`DaemonError::Storage`] when the saved machines cannot be read.
    fn machines(&self) -> Result<Machines, DaemonError>;

    /// Save a machine once it has answered, and return its id. A machine
    /// that does not answer, or does not accept the token, is not saved.
    ///
    /// # Errors
    /// [`DaemonError::Pinned`] under an environment pin, and the machine's
    /// own failure when it does not answer.
    fn add(&self, machine: &NewMachine) -> Result<String, DaemonError>;

    /// Forget a saved machine. If it was selected, this computer is.
    ///
    /// # Errors
    /// [`DaemonError::UnknownMachine`] for an id that is not saved.
    fn forget(&self, id: &str) -> Result<(), DaemonError>;

    /// Give a saved machine another name.
    ///
    /// # Errors
    /// [`DaemonError::Invalid`] for a blank name and
    /// [`DaemonError::UnknownMachine`] for an id that is not saved.
    fn rename(&self, id: &str, name: &str) -> Result<(), DaemonError>;

    /// Machines on the person's Tailscale network that run Archductor.
    /// Empty when there is no Tailscale here: that is the usual case, not a
    /// failure.
    ///
    /// # Errors
    /// [`DaemonError::Storage`] when the saved machines cannot be read.
    fn nearby(&self) -> Result<Vec<Nearby>, DaemonError>;
}
