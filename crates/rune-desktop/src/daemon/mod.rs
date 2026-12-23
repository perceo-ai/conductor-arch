//! Talking to the archcar daemon. This is the only module that does.
//!
//! - [`Daemon`] is the handle in `AppState`. Screens call
//!   [`Daemon::request`] and get the answer back as a state change.
//! - [`Transport`] is the wire. [`live`] is the real daemon through core's
//!   client; [`fake`] answers from memory for tests and headless renders.
//!   [`Bounded`] puts the request bound on either.
//! - [`DaemonId`] says which daemon, and [`Epoch`] counts the switches, so
//!   an answer from one machine never lands on another's screen.
//! - [`DaemonError`] is every way a call fails, typed.
//! - [`machines`] is the saved machines and the selection the CLI shares,
//!   and [`Directory`] is how the app lists and changes them.
//! - [`transfer`] copies or moves a workspace between two machines, through
//!   the same core function the CLI calls.
//! - [`inventory`] reads the lists the sidebar and most screens show.
//! - [`layouts`] reads and writes layout presets.
//! - [`events`] keeps the live event subscription open.
//! - [`limits`] holds every timeout and size limit.
//!
//! Requests, responses and events are core's protocol types, never copies,
//! and so is everything about finding the daemon: socket paths, the endpoint
//! file, service units, the saved-machines files.

mod address;
mod bounded;
mod directory;
mod error;
pub mod events;
pub mod fake;
mod handle;
mod identity;
pub mod inventory;
pub mod layouts;
pub mod limits;
pub mod live;
pub mod machines;
pub mod sidecar;
pub mod transfer;
mod transport;

pub use address::{AddressError, MachineAddress};
pub use bounded::Bounded;
pub use directory::{Directory, Nearby, NewMachine};
pub use error::{DaemonError, SshFailure};
pub(crate) use handle::spawn_or_run;
pub use handle::{Daemon, Execution};
pub use identity::{DaemonId, Epoch, Selection};
pub use limits::Limits;
pub use transport::Transport;

#[cfg(test)]
mod tests;
