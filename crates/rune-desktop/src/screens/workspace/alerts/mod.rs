//! Telling the person a chat needs them: the finished edge, the "finished,
//! not seen" mark, the sound, and system notifications.
//!
//! The rules are pure and live in `domain`: `domain::chat::busy` says when
//! a chat is working and when it stops, `domain::alerts` says when the app
//! may interrupt. `os::alerts` does the interrupting. This module joins
//! them to what the app knows:
//!
//! - `update`: every daemon event and every frame, turned into readings of
//!   each chat, and what a finished edge sets off.
//! - `notify`: the four events that become system notifications.
//! - `open`: a click on one of them leads to its chat.
//! - `next`: going to the next chat that needs the person.
//! - `asks`: what each waiting agent asked, in words.
//! - `duty`: whether a running Archductor speaks for a chat, which keeps it
//!   quiet.
//! - `left_open`: questions an Archductor went down on, announced after all.
//! - `find`: whose a chat is, which both of those need.
//! - `model`: what views ask: is this chat on screen, what does its tab or
//!   its workspace's row say.
//!
//! It is not a screen and draws nothing. The workspace screen passes it
//! events and frames because the chats it reads are that screen's
//! (`chat::State`).

mod asks;
mod duty;
mod find;
mod left_open;
mod model;
mod next;
mod notify;
mod open;
mod state;
mod update;

#[cfg(test)]
mod tests;

pub use asks::{asked_in, on_inventory};
pub use left_open::{on_resync, on_tick as look_for_questions};
pub use model::{mark, on_screen, viewing, workspace_finished};
pub use next::{go_to_next, go_to_unread_in};
pub use open::{advance, open, open_chat};
pub use state::State;
pub use update::{on_daemon_event, on_tick};
