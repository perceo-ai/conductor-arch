//! The chat timeline: one chat's rows, kept current and scrolled sensibly.
//!
//! - `state`: what the app knows about each chat it has opened.
//! - `pull`: one read of a chat from the daemon.
//! - `sync`: when to read (events are coalesced into one read at a time).
//! - `scroll`: where the reader is and when the view may move.
//! - `places`: keeping that over a restart.
//! - `update`, `events`, `frame`: every change to the above, by cause: a
//!   person, the daemon, the passing of a frame.
//! - `view`, `list`, `rows`, `rail`, `loader`: drawing.
//! - `cards`: what the reader has opened, and the pictures fetched.
//! - `viewer`: one picture, large.
//! - `subagent`: a subagent's work on its own, for its tab.
//! - `links`: where a link or a file name goes when pressed.
//! - `prompts`: what the agent asks mid-turn (permissions, questions,
//!   plans) and the answers (WP-13).
//! - `find`: find in chat, over the whole stored history (WP-13).
//!
//! State is keyed by chat, not by workspace. This module does not choose
//! which chat a pane shows: a screen draws one with [`view`] and tells
//! [`showing`] each frame which chats it drew.

mod cards;
mod commands;
mod estimate;
mod events;
pub mod find;
mod frame;
pub(super) mod keys;
mod links;
mod list;
mod loader;
mod places;
pub mod prompts;
mod pull;
mod quoted;
mod rail;
mod rows;
mod scroll;
mod state;
pub mod subagent;
mod sync;
mod update;
mod view;
mod viewer;

#[cfg(test)]
mod tests;

pub use commands::{can_run, run_command};
pub use state::{Chat, Load, Phase, State};
pub use events::{on_daemon_event, on_resync};
pub use frame::on_tick;
pub use places::{forget_places, keep_places};
pub use pull::{CutOff, Limit, Pulled, read, waiting};
pub use quoted::markdown as quoted;
pub use update::{MarkStep, Msg, showing, update};
pub use view::view;
