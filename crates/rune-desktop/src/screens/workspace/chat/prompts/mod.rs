//! What an agent asks the reader mid-turn, and the answers.
//!
//! - A **permission** or a **question** is a banner under the timeline:
//!   answering it is the next thing the reader has to do before the turn
//!   can go on. It takes keyboard focus when it appears and is announced.
//! - A **plan** is a card in the timeline, after the last row, because it
//!   is a message like any other and should scroll with the rest.
//!
//! Which ask is which is decided in `domain::chat::ask`. Every answer goes
//! to the daemon through [`update`]; nothing is taken off screen here. The
//! daemon's "resolved" event, and the read that follows it, does that.

mod banner;
mod permission;
mod plan;
mod questions;
mod state;
mod update;
mod wizard;

#[cfg(test)]
mod tests;

pub use banner::view as banner;
pub use plan::{approve_keys, view as plan_card};
pub use state::State;
pub use update::{Msg, on_tick, read, update};
