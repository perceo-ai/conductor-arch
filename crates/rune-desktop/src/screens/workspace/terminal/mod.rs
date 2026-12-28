//! The terminal dock under a workspace: the Setup and Run consoles and up to
//! six terminals.
//!
//! A terminal is the daemon's drawing of the shell's screen, shown in a
//! monospace grid; keys go to the daemon as the bytes a terminal would send.
//! State is in [`state`], every change in [`update`] and [`console`], and
//! the drawing in [`view`], [`console_view`] and [`surface`]. What other
//! work packages will supply is in [`seams`].

mod console;
mod console_view;
mod input;
mod keys;
mod limits;
mod screen;
mod scripts;
mod seams;
mod session;
mod state;
mod surface;
mod update;
mod view;

#[cfg(test)]
pub(super) mod tests;

pub use scripts::{Availability, Runnable, ScriptKind};
pub use state::{Output, State, TerminalId};
pub use session::{on_daemon_event, on_resync};
pub use update::{Msg, on_tick, update};
pub use view::view;
