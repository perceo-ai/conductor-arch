//! Talking to the archcar daemon. This is the only module that does.
//!
//! - [`Daemon`] is the handle in `AppState`. Screens call
//!   [`Daemon::request`] and get the answer back as a state change.
//! - [`Transport`] is the wire. [`live`] is the real daemon through core's
//!   client; [`fake`] answers from memory for tests and headless renders.
//! - [`inventory`] reads the lists the sidebar and most screens show.
//! - [`events`] keeps the live event subscription open.
//!
//! Requests, responses and events are core's protocol types, never copies.

pub mod events;
pub mod fake;
mod handle;
pub mod inventory;
pub mod live;
mod transport;

pub use handle::{Daemon, Execution};
pub use transport::{DaemonError, Transport};
