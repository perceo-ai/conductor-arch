//! The chat timeline: one chat's rows, kept current and scrolled sensibly.
//!
//! - `state`: what the app knows about each chat it has opened.
//! - `pull`: one read of a chat from the daemon.
//! - `sync`: when to read (events are coalesced into one read at a time).
//! - `scroll`: where the reader is and when the view may move.
//! - `update`, `events`, `frame`: every change to the above, by cause: a
//!   person, the daemon, the passing of a frame.
//! - `view`, `list`, `rows`, `rail`, `loader`: drawing.
//!
//! State is keyed by chat, not by workspace, so any screen that shows a
//! chat draws it with [`view`] after sending [`Msg::Show`].

mod estimate;
mod events;
mod frame;
mod keys;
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
mod bench;
#[cfg(test)]
mod tests;

pub use state::{Chat, Load, Phase, State, Threads};
pub use events::{on_daemon_event, on_resync};
pub use frame::on_poll;
pub use update::{MarkStep, Msg, update};
pub use view::{loading, view};
