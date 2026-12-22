//! The settings model. Two homes, each with one owner:
//!
//! - [`Appearance`] is shared with every Archductor surface. The daemon
//!   stores it; this app reads it and never keeps its own copy on disk.
//! - [`DevicePrefs`] belongs to this app on this device: one typed,
//!   versioned file. Anything device-local a screen needs to remember is a
//!   field there, not another file.

mod appearance;
mod device;
mod keymap;

pub use appearance::Appearance;
pub use device::{DevicePrefs, PREFS_VERSION, PrefsError, PrefsStore};
pub use keymap::KeymapOverrides;
