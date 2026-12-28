//! The file tab: one file from the workspace, as its changes (Diff), its
//! text (Edit) or its rendered form (Preview), with its review comments.
//!
//! One file is open per workspace; opening another replaces it. An unsaved
//! edit is never lost by that: it is set aside and comes back when the file
//! is opened again.

mod comments;
mod disk;
mod editor;
mod in_diff;
mod preview;
mod review;
mod state;
mod update;
mod view;

pub use state::{Comments, Editor, Mode, OpenFile, Place, SaveState, State, TextLoad};
pub(super) use in_diff::{begin, commentable, draw, place};
pub(super) use update::show_diff;
pub use update::{Msg, update};
pub use view::{FOCUS_KEY, is_open, view};
pub(super) use editor::on_tick;

#[cfg(test)]
mod tests;
