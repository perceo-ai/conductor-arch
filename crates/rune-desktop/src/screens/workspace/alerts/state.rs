//! What the app remembers about chats that may need someone. Lives at
//! `app.screens.workspace.alerts`, so it starts empty on another machine:
//! chat ids are per machine.

use std::collections::HashMap;

use super::asks::Asks;
use super::left_open::LeftOpen;
use super::open::Opening;
use crate::domain::chat::busy::Edges;

#[derive(Debug, Default)]
pub struct State {
    pub(super) edges: Edges,
    /// Chats that finished and have not been looked at since, the one that
    /// has waited longest first.
    pub(super) unseen: Vec<i64>,
    /// The workspace each chat is in, by name, as events have said. Chats
    /// in an open pane are found in that pane's list instead.
    pub(super) places: HashMap<i64, String>,
    /// The chat each live agent session serves.
    pub(super) sessions: HashMap<i64, i64>,
    /// Chats the app has not opened that are being read to see whether they
    /// finished. The flag says another read is owed once this one lands.
    pub(super) probes: HashMap<i64, bool>,
    /// What the agents that wait asked.
    pub(super) asks: Asks,
    /// Which questions were announced, and when to look for others.
    pub(super) left_open: LeftOpen,
    /// The chat a clicked notification is about, until it is on show.
    pub(super) opening: Option<Opening>,
}
