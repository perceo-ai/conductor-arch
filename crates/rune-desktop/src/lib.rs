//! The Archductor desktop app on Rune: a native client of the archcar daemon.
//!
//! Start with `docs/rune/ARCHITECTURE.md`. In short:
//!
//! - [`state`] is the one state tree and [`update`] the one place it changes.
//! - [`daemon`] is the only way to talk to archcar.
//! - [`screens`] holds one folder per screen, listed once in its registry.
//! - [`os`] is everything asked of the computer the app runs on: the window,
//!   links, files, editors, `git` and `gh`, the log.
//! - [`shell`] is the window frame: the sidebar, the toolbar, the palette.
//! - [`commands`] is everything the keyboard, the palette and the menu bar
//!   can ask for, declared once.
//! - [`ui`] holds shared components, [`theme`] every design token and
//!   [`strings`] every word a person reads.
//! - [`testing`] renders all of it without a window or a daemon.

pub mod app;
pub mod commands;
pub mod daemon;
pub mod domain;
pub mod os;
pub mod screens;
pub mod settings;
pub mod shell;
pub mod state;
pub mod strings;
pub mod testing;
pub mod theme;
pub mod ui;
pub mod update;
