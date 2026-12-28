//! The diff viewer: one file's changes in a chosen scope, or a whole
//! commit. Opened from the Changes panel.
//!
//! The Files work package (PARITY.md WP-16) wraps the file case in its file
//! tab, beside Edit and Preview.

mod put_away;
mod state;
mod update;
mod view;

pub use state::{State, Target, Viewer};
pub(super) use update::{on_tick, reveal};
pub use update::{Msg, came_back, update};
pub use view::{body, view};

#[cfg(test)]
mod tests;
