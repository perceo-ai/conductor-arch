//! The settings model. Two homes, each with one owner:
//!
//! - [`Appearance`] is shared with every Archductor surface. The daemon
//!   stores it; this app reads it. [`DevicePrefs`] remembers the last look
//!   read, only so the window can open in it.
//! - [`DevicePrefs`] belongs to this app on this device: one typed,
//!   versioned file. Anything device-local a screen needs to remember is a
//!   field there, not another file.

mod appearance;
mod device;
mod keymap;

pub use appearance::{Appearance, DEFAULT_SCROLLBACK, Font, Fonts, SCROLLBACK_RANGE};
pub use device::{DevicePrefs, PREFS_VERSION, PrefsError, PrefsStore};
pub use keymap::KeymapOverrides;
