//! Where this package meets ones that have not landed, and the owner
//! decisions it had to take a side on. Each is one item here, so changing
//! one is one edit.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::LayoutPresetId;

/// Owner decision (PARITY 3.5, decision 7): does collapsing a group change
/// the preset? Electron said yes: collapsing forked a built-in and saved the
/// fork to every client. Here it is `false`: a collapsed group and the tab
/// showing in each group are how this window looks right now. They are
/// stored with the preset only when something structural is saved (a panel
/// added, hidden, moved, or a split resized).
pub const COLLAPSE_EDITS_PRESET: bool = false;

/// Owner decision (PARITY WP-08, "Split handles exist only in edit mode"):
/// may splits be resized outside edit mode? Electron said no, and so does
/// this until the owner says otherwise; `true` puts the handles on always.
pub const RESIZE_OUTSIDE_EDIT_MODE: bool = false;

/// An id for a preset the person just made. Electron used `custom-<uuid>`;
/// the daemon only needs it unique and not a built-in's.
#[must_use]
pub fn new_preset_id() -> LayoutPresetId {
    let moment = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    // The standard library seeds each `RandomState` from the OS.
    let random = RandomState::new().build_hasher().finish();
    LayoutPresetId(format!("custom-{moment:x}-{random:016x}"))
}
