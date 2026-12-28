//! What the Archductor screen holds. Lives at `app.screens.archductor`, and
//! is reset when the app moves to another machine.
//!
//! The Archductors themselves are the inventory's. Kept here is only what a
//! person is in the middle of, the open dialog, and how each Archductor's
//! chat runs. What is being written to one is the composer's draft.

use std::collections::HashMap;

use rune::TextEdit;

use super::actions::Latest;
use super::catalog::Catalog;
use super::decisions::Replies;
use super::selection::Selection;
use crate::screens::dialogs::Submit;
use crate::screens::workspace::ChatSummary;

/// The new-Archductor dialog.
pub struct CreateForm {
    pub name: TextEdit,
    /// The agent picked. `None` follows this device's choice for new chats.
    pub agent: Option<String>,
    /// The model picked with it. `None` is the one remembered for the
    /// agent, else the agent's default.
    pub model: Option<String>,
    pub instructions: TextEdit,
    pub selection: Selection,
    /// The picker is showing in place of the form, holding this draft of
    /// the selection until it is used or dropped.
    pub choosing: Option<Selection>,
    pub filter: TextEdit,
    pub name_needed: bool,
    pub submit: Submit,
    pub opener: Option<String>,
    pub(super) serial: u64,
}

/// The dialog that changes what one Archductor watches.
pub struct WatchForm {
    pub archductor: i64,
    pub selection: Selection,
    pub filter: TextEdit,
    pub submit: Submit,
    pub opener: Option<String>,
    pub(super) serial: u64,
}

#[derive(Default)]
pub struct State {
    pub catalog: Catalog,
    /// How each Archductor's chat runs, by chat id, once the daemon has
    /// listed it. See `chat.rs`.
    pub chats: HashMap<i64, ChatSummary>,
    /// What the Archductor on show did lately, as last read.
    pub latest: Latest,
    /// What is being replied to the decisions it asked for.
    pub replies: Replies,
    pub create: Option<CreateForm>,
    pub watch: Option<WatchForm>,
    /// Counts dialog openings, so an answer for an earlier one is not
    /// mistaken for the form on screen.
    pub(super) serial: u64,
}

impl State {
    pub(super) const fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}
