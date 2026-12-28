//! The Files panel: the workspace's files as a tree. Choosing a file opens
//! it in the file tab; a row's context menu opens it outside the app.
//!
//! Parity scope (PARITY.md WP-16): one flat list from the daemon built into
//! a tree, folders closed at first. A filter box, lazily loaded folders,
//! copy path and mention in chat are new features, not part of this panel.

mod state;
mod update;
mod view;

pub use state::{Listing, State, TREE_KEY};
pub use update::{Files, Msg, sync, update};
pub use view::view;

#[cfg(test)]
mod tests;
