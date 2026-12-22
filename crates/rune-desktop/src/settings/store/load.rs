//! Reading the file: what was found, and which store to save to afterwards.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::PrefsStore;
use crate::settings::device::{DevicePrefs, PREFS_VERSION};
use crate::settings::migrate;

/// What reading the file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadReport {
    /// Nothing is kept on disk for this run.
    NotStored,
    /// No file yet: a first run.
    Fresh,
    Current,
    /// An older build wrote the file. It was brought up to date in memory
    /// and is rewritten in the new shape by the next save.
    Migrated {
        from: u32,
    },
    /// The file could not be understood. The app started with defaults and
    /// the file was moved to `kept`, where a person can still read it.
    Damaged {
        kept: PathBuf,
    },
    /// The file could not be understood and could not be moved aside. The
    /// app started with defaults and writes nothing this run, so the file at
    /// `path` survives.
    DamagedInPlace {
        path: PathBuf,
    },
    /// A newer build wrote the file. This build uses defaults and writes
    /// nothing this run, so what the newer build saved survives.
    Newer {
        version: u32,
    },
    /// The file exists and could not be read. Nothing is written this run.
    Unreadable {
        path: PathBuf,
        reason: String,
    },
}

/// What [`PrefsStore::load`] hands back.
#[derive(Debug)]
pub struct Loaded {
    pub prefs: DevicePrefs,
    /// The store to save to for the rest of this run. It is not always the
    /// one that was loaded: see [`LoadReport`].
    pub store: PrefsStore,
    pub report: LoadReport,
}

impl PrefsStore {
    /// Read preferences, and get back the store to save them to.
    #[must_use]
    pub fn load(self) -> Loaded {
        let Some(path) = self.path().map(Path::to_owned) else {
            return self.loaded(DevicePrefs::default(), LoadReport::NotStored);
        };
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return self.loaded(DevicePrefs::default(), LoadReport::Fresh);
            }
            Err(error) => {
                let reason = error.to_string();
                return Self::read_only(LoadReport::Unreadable { path, reason });
            }
        };
        match read_document(&bytes) {
            Read::Usable { prefs, from } if from == PREFS_VERSION => {
                self.loaded(*prefs, LoadReport::Current)
            }
            Read::Usable { prefs, from } => self.loaded(*prefs, LoadReport::Migrated { from }),
            Read::Newer { version } => Self::read_only(LoadReport::Newer { version }),
            Read::Damaged => match move_aside(&path) {
                Ok(kept) => self.loaded(DevicePrefs::default(), LoadReport::Damaged { kept }),
                Err(_) => Self::read_only(LoadReport::DamagedInPlace { path }),
            },
        }
    }

    fn loaded(self, prefs: DevicePrefs, report: LoadReport) -> Loaded {
        Loaded {
            prefs,
            store: self,
            report,
        }
    }

    /// Defaults, and a store that writes nothing: the file on disk is not
    /// ours to replace.
    fn read_only(report: LoadReport) -> Loaded {
        Self::memory().loaded(DevicePrefs::default(), report)
    }
}

enum Read {
    Usable { prefs: Box<DevicePrefs>, from: u32 },
    Newer { version: u32 },
    Damaged,
}

fn read_document(bytes: &[u8]) -> Read {
    let Ok(Value::Object(mut document)) = serde_json::from_slice(bytes) else {
        return Read::Damaged;
    };
    let Some(from) = migrate::version_of(&document) else {
        return Read::Damaged;
    };
    if from > PREFS_VERSION {
        return Read::Newer { version: from };
    }
    migrate::upgrade(&mut document, from);
    match serde_json::from_value::<DevicePrefs>(Value::Object(document)) {
        Ok(prefs) => Read::Usable {
            prefs: Box::new(prefs.repaired()),
            from,
        },
        Err(_) => Read::Damaged,
    }
}

/// Rename a file this build cannot use, so the next save does not destroy
/// it. Returns where it went.
fn move_aside(path: &Path) -> io::Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let kept = path.with_extension(format!("damaged-{stamp}.json"));
    fs::rename(path, &kept)?;
    Ok(kept)
}
