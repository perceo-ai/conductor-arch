//! The settings model. Two homes, each with one owner:
//!
//! - [`Appearance`] is shared with every Archductor surface. The daemon
//!   stores it; this app reads it and never keeps its own copy on disk.
//! - [`DevicePrefs`] belongs to this app on this device: one typed,
//!   versioned file. Anything device-local a screen needs to remember is a
//!   field there, not another file.
//!
//! [`DevicePrefs`] has a section per concern (`chat`, `sounds`, `keymap`,
//! `window`, `updates`) and one [`DaemonView`] per daemon for what only
//! makes sense on that daemon: pins, panes, the last layout and chat of
//! each workspace. Read a view with `app.prefs.view(&app.daemon.identity())`.

mod appearance;
mod device;
mod keymap;
mod migrate;
mod store;
mod view;

#[cfg(test)]
mod tests;

pub use appearance::Appearance;
pub use device::{
    ChatPrefs, DevicePrefs, ModelChoice, PREFS_VERSION, ReleaseVersion, SoundPrefs, UpdatePrefs,
    WindowPrefs,
};
pub use keymap::{CommandId, Keymap};
pub use store::{LoadReport, Loaded, PrefsError, PrefsStore, SaveOutcome};
pub use view::{DaemonView, DaemonViews, PaneLayout, Sighting, SplitDirection};
