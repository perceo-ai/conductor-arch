//! The composer: where a person writes to a chat's agent.
//!
//! - `document`, `draft`: what is typed. Text with chips in it, one draft
//!   per chat and machine.
//! - `saved`: keeping drafts over a restart, and which chats have one.
//! - `mention`: what `@`, `/` and `#` offer.
//! - `send`: the one path a message takes out.
//! - `edit`: a queued message, back in the input.
//! - `controls`: model, effort, fast, plan and ask.
//! - `recall`: Up and Down through what was sent before.
//! - `typing`: typing with the keyboard elsewhere starts a message.
//! - `paste`: long text, images and files become chips.
//! - `quote`: text selected in the chat becomes a chip.
//! - `sources`: what is read from the daemon.
//! - `model`: what one composer shows, worked out from state.
//! - `update`: every change, by what a person did.
//! - `tasks`: what runs in the background, above the box.
//! - `view` and the files beside it: drawing.
//! - `handoff`: where the keyboard goes when the button it is on goes away.
//! - `seams`: where this meets packages that have not landed.
//!
//! The workbench draws one with [`view`] under each chat's timeline.

mod banner;
mod context;
mod controls;
mod cut_off;
mod document;
mod draft;
mod edit;
pub mod handoff;
mod input;
pub mod keys;
mod limits;
mod mention;
mod menu;
mod model;
mod paste;
mod preparing;
mod queue;
mod recall;
mod saved;
pub mod quote;
mod seams;
mod send;
mod sources;
mod state;
mod tasks;
mod toolbar;
mod typing;
mod update;
mod usage_limit;
mod view;

#[cfg(test)]
mod tests;

pub use model::target;
pub use saved::{collect, drop_forgotten, has_draft, is_writing, workspace_has_draft};
pub use send::Delivery;
pub use state::State;
pub use typing::typed_elsewhere;
pub use update::{Msg, QueueAction, can_run, on_daemon_event, on_resync, on_tick, run_command, showing, update};
pub use view::view;
