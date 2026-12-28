//! What the sidebar keeps besides the inventory: the saved machines its
//! switcher offers, and what the pointer is doing to the rows.

use std::collections::BTreeSet;

use super::arrange::Landing;
use crate::daemon::Nearby;
use crate::daemon::machines::Machine;
use crate::domain::WorkspaceId;

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Saved machines, as last read. The CLI can change the list at any
    /// time, so it is read again with every inventory read.
    pub machines: Vec<Machine>,
    /// Why the list could not be read, written for people.
    pub machines_problem: Option<String>,
    /// Machines found on the person's Tailscale network, as last looked.
    /// Looking costs a call to the network, so it is done when the app
    /// starts and when the saved list changes, not with every read.
    pub nearby: Vec<Nearby>,
    /// Whether that look has been asked for yet.
    pub looked_nearby: bool,
    /// The rows selected with Command-click and Shift-click. Not the
    /// workspace on show, which is the route's.
    pub selected: BTreeSet<WorkspaceId>,
    /// The row a Shift-click selects from.
    pub anchor: Option<WorkspaceId>,
    /// Where the row being dragged would land.
    pub landing: Option<Landing>,
}
