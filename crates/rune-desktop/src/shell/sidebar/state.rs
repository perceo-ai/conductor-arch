//! What the sidebar keeps besides the inventory: the saved machines its
//! switcher offers.

use super::handoff::Requested;
use crate::daemon::machines::Machine;

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Saved machines, as last read. The CLI can change the list at any
    /// time, so it is read again with every inventory read.
    pub machines: Vec<Machine>,
    /// Why the list could not be read, written for people.
    pub machines_problem: Option<String>,
    /// What was last asked of a part of the app that is not built yet.
    pub requested: Requested,
}
