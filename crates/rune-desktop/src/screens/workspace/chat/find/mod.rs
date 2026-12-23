//! Find in chat: a bar over the timeline that searches the chat's whole
//! stored history, not just the rows on screen.
//!
//! The search itself is `domain::chat::search`. This module owns the bar,
//! when a search runs (off the UI thread, one at a time), and getting the
//! reader to a match: a match older than the rows held widens the chat's
//! window first and jumps once the row has arrived.

mod state;
mod update;
mod view;

#[cfg(test)]
mod tests;

pub use state::State;
pub use update::{Msg, on_tick, open, read, update};
pub use view::{landing, mark, view};
