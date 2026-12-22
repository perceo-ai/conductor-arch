//! What this app remembers on this device: one file, typed, versioned.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use archductor_core::paths::AppPaths;
use serde::{Deserialize, Serialize};

use super::{Appearance, KeymapOverrides};
use crate::theme::size;

/// Bump when a field changes meaning, and migrate in [`DevicePrefs::migrate`].
pub const PREFS_VERSION: u32 = 1;

const FILE_NAME: &str = "rune-desktop-prefs.json";

/// Device-local preferences. Add a field here (with a serde default) rather
/// than a new file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePrefs {
    pub version: u32,
    pub sidebar_width: f32,
    pub sidebar_open: bool,
    /// Workspace names kept at the top of their repository.
    pub pinned_workspaces: BTreeSet<String>,
    /// Sidebar sections the person folded shut, by section key.
    pub collapsed_sections: BTreeSet<String>,
    /// Keyboard shortcuts the person changed from the defaults.
    pub keymap: KeymapOverrides,
    /// The look as last read from Archductor's background service. Not a
    /// second home for it: only what the window opens in, so a light theme
    /// does not start with a dark frame while the service answers.
    pub last_appearance: Option<Appearance>,
}

impl Default for DevicePrefs {
    fn default() -> Self {
        Self {
            version: PREFS_VERSION,
            sidebar_width: size::SIDEBAR_DEFAULT,
            sidebar_open: true,
            pinned_workspaces: BTreeSet::new(),
            collapsed_sections: BTreeSet::new(),
            keymap: KeymapOverrides::default(),
            last_appearance: None,
        }
    }
}

impl DevicePrefs {
    /// Bring a file written by an older build up to date.
    fn migrate(self) -> Self {
        Self {
            version: PREFS_VERSION,
            sidebar_width: self
                .sidebar_width
                .clamp(size::SIDEBAR_MIN, size::SIDEBAR_MAX),
            ..self
        }
    }
}

/// Why preferences could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum PrefsError {
    #[error("could not write {path}: {source}")]
    Write {
        path: String,
        source: std::io::Error,
    },
    #[error("could not encode preferences: {0}")]
    Encode(#[from] serde_json::Error),
}

/// Where [`DevicePrefs`] are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrefsStore {
    /// Nowhere: tests and headless renders, which must not read or write the
    /// person's real preferences.
    Memory,
    File(PathBuf),
}

impl PrefsStore {
    /// The real file, in Archductor's state directory.
    #[must_use]
    pub fn for_paths(paths: &AppPaths) -> Self {
        Self::File(paths.state_dir.join(FILE_NAME))
    }

    /// Read preferences, and get back the store to save them to.
    ///
    /// A missing or unreadable file is not an error: the app starts with
    /// defaults. A file from a newer build is not understood, so this run
    /// uses defaults and the returned store is [`Self::Memory`]: nothing this
    /// build does may overwrite what the newer build saved.
    #[must_use]
    pub fn load(self) -> (DevicePrefs, Self) {
        let Self::File(path) = &self else {
            return (DevicePrefs::default(), self);
        };
        let saved = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<DevicePrefs>(&bytes).ok());
        match saved {
            Some(prefs) if prefs.version > PREFS_VERSION => (DevicePrefs::default(), Self::Memory),
            Some(prefs) => (prefs.migrate(), self),
            None => (DevicePrefs::default(), self),
        }
    }

    /// Write preferences, replacing the file in one step so a crash cannot
    /// leave half a file.
    ///
    /// # Errors
    /// [`PrefsError`] when the file cannot be encoded or written.
    pub fn save(&self, prefs: &DevicePrefs) -> Result<(), PrefsError> {
        let Self::File(path) = self else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(prefs)?;
        let write_error = |source| PrefsError::Write {
            path: path.display().to_string(),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(write_error)?;
        }
        let staging = path.with_extension("json.tmp");
        fs::write(&staging, bytes).map_err(write_error)?;
        fs::rename(&staging, path).map_err(write_error)
    }
}

#[cfg(test)]
mod tests {
    use super::{DevicePrefs, PREFS_VERSION, PrefsStore};
    use crate::theme::size;

    fn scratch(name: &str) -> PrefsStore {
        let dir =
            std::env::temp_dir().join(format!("archductor-rune-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        PrefsStore::File(dir.join("prefs.json"))
    }

    #[test]
    fn a_missing_file_means_defaults() {
        assert_eq!(scratch("missing").load().0, DevicePrefs::default());
        assert_eq!(PrefsStore::Memory.load().0, DevicePrefs::default());
    }

    #[test]
    fn saved_preferences_are_read_back() {
        let store = scratch("round-trip");
        let mut prefs = DevicePrefs::default();
        prefs.pinned_workspaces.insert("tokyo".to_owned());
        prefs.sidebar_open = false;
        store.save(&prefs).unwrap();
        assert_eq!(store.load().0, prefs);
    }

    #[test]
    fn older_and_damaged_files_are_repaired_not_trusted() {
        let store = scratch("repair");
        let PrefsStore::File(path) = &store else {
            unreachable!()
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, r#"{"version":0,"sidebar_width":9000.0}"#).unwrap();
        let (loaded, kept) = store.clone().load();
        assert_eq!(kept, store, "an older file is ours to rewrite");
        assert_eq!(loaded.version, PREFS_VERSION);
        assert!((loaded.sidebar_width - size::SIDEBAR_MAX).abs() < f32::EPSILON);
        assert!(loaded.sidebar_open, "fields the file lacks take defaults");

        std::fs::write(path, "not json").unwrap();
        assert_eq!(store.clone().load().0, DevicePrefs::default());
    }

    #[test]
    fn a_file_from_a_newer_build_is_never_overwritten() {
        let store = scratch("newer");
        let PrefsStore::File(path) = &store else {
            unreachable!()
        };
        let newer = r#"{"version":999,"sidebar_open":false,"added_later":[1,2]}"#;
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, newer).unwrap();

        let (prefs, store_for_this_run) = store.clone().load();
        assert_eq!(prefs, DevicePrefs::default());
        store_for_this_run.save(&prefs).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), newer);
    }
}
