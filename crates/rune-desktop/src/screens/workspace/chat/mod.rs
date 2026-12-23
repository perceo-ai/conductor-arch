//! The chat timeline: one chat's rows, kept current and scrolled sensibly.
//!
//! - `state`: what the app knows about each chat it has opened.
//! - `pull`: one read of a chat from the daemon.
//! - `sync`: when to read (events are coalesced into one read at a time).
//! - `scroll`: where the reader is and when the view may move.
//! - `update`, `events`, `frame`: every change to the above, by cause: a
//!   person, the daemon, the passing of a frame.
//! - `view`, `list`, `rows`, `rail`, `loader`: drawing.
//! - `cards`: what the reader has opened, and the pictures fetched.
//! - `links`: where a link or a file name goes when pressed.
//!
//! State is keyed by chat, not by workspace. This module does not choose
//! which chat a pane shows: a screen draws one with [`view`] and tells
//! [`showing`] each frame which chats it drew.

mod cards;
mod estimate;
mod events;
mod frame;
mod keys;
mod links;
mod list;
mod loader;
mod pull;
mod rail;
mod rows;
mod scroll;
mod state;
mod sync;
mod update;
mod view;

#[cfg(test)]
mod tests;

pub use state::{Chat, Load, Phase, State};
pub use events::{on_daemon_event, on_resync};
pub use frame::on_tick;
pub use pull::{Pulled, read};
pub use update::{MarkStep, Msg, showing, update};
pub use view::view;
