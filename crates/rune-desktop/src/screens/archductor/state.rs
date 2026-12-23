//! What the Archductor screen holds. Lives at `app.screens.archductor`, and
//! is reset when the app moves to another machine.
//!
//! The Archductors themselves are the inventory's. Kept here is only what a
//! person is in the middle of: a message being written, and the open dialog.

use std::collections::HashMap;

use rune::TextEdit;

use super::catalog::Catalog;
use super::selection::Selection;
use crate::screens::dialogs::Submit;

/// The message being written to one Archductor.
#[derive(Default)]
pub struct Draft {
    pub text: TextEdit,
    /// Sent and not yet accepted by the daemon.
    pub sending: bool,
}

/// The new-Archductor dialog.
pub struct CreateForm {
    pub name: TextEdit,
    /// The agent picked. `None` follows this device's choice for new chats.
    pub agent: Option<String>,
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
    /// By Archductor id. A draft outlives leaving the page and coming back.
    pub drafts: HashMap<i64, Draft>,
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
