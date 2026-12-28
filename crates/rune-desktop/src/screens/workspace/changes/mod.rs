//! The Changes panel: which files changed in a workspace, for all changes,
//! uncommitted work, or one recent commit.
//!
//! Like the Electron panel it lists and opens; it does not stage, commit or
//! push (PARITY.md Part 1, section 1.1).

mod comments;
mod model;
mod scope_picker;
mod state;
mod update;
mod view;

pub use comments::{Stop, next_button};
pub use state::{Panel, State};
pub use update::{Msg, update};
pub use view::view;

#[cfg(test)]
mod tests;
