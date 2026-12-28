//! The pull request strip, the Checks panel and the review button.
//!
//! Three views over one piece of state: the checks summary for the
//! workspace on screen, read once and shared. The buttons do not run git:
//! they put a request to the agent in the workspace's chat (`agent`).
//!
//! Hosts draw [`strip::view`], [`checks_panel::view`] and
//! [`review::button`] wherever their layout wants them.

mod agent;
pub mod checks_panel;
mod failure;
pub mod model;
mod next_branch;
mod panel;
pub mod review;
mod rows;
mod seams;
mod ship;
mod state;
pub mod strip;
mod tick;
mod update;

#[cfg(test)]
mod tests;

pub use state::{Asking, Entry, State};
pub use tick::on_tick;
pub use update::{Msg, on_daemon_event, on_resync, open_in_browser, update};
