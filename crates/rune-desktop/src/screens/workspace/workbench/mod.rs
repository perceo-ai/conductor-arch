//! The workbench: what a workspace shows, as a tree of splits whose leaves
//! are tab groups of panels, arranged by a named layout preset.
//!
//! - [`model`] is the layout itself: pure data, pure functions, and the
//!   stored format shared with Electron.
//! - [`registry`] is the twelve panels. A panel's package plugs its view in
//!   there.
//! - [`State`] is what the workbench remembers; [`update`] with a [`Msg`] is
//!   the only thing that changes it. `sync` keeps presets in step with the
//!   daemon.
//! - [`view`] draws a pane's workbench, whole for the pane with focus and
//!   the chat alone for the other; [`layout_menu`] is the layout controls
//!   for a pane's top bar.
//! - [`seams`] holds the stand-ins for packages that have not landed and
//!   the owner decisions this package took a side on.
//!
//! - [`commands`] answers for the layout shortcuts and palette entries.
//!
//! Other packages send [`Msg::Reveal`] to bring a panel on screen, as
//! opening a file does.

pub mod commands;
pub mod model;
pub mod registry;
pub mod seams;
mod state;
mod sync;
mod update;
mod view;

#[cfg(test)]
pub(super) mod tests;

pub use state::{State, active, active_for, is_showing, workspace};
pub use sync::{on_tick, resync};
pub use update::{Msg, send, update};
pub use view::{Extent, layout_menu, view};
