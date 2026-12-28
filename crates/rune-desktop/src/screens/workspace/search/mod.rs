//! Finding text inside the workspace's files, from the top of the Files
//! panel. While there is text, what it finds takes the tree's place.
//!
//! The service searches; this asks as the person types, lists every line that matched
//! under its file, and opens one in the editor.

mod state;
mod update;
mod view;

pub use state::{Choice, Search, State};
pub use update::{Msg, on_tick, open, update};
pub use view::{form, results};

#[cfg(test)]
mod tests;
