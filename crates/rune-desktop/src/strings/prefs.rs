//! What this device remembers, when reading or writing it goes wrong.

use crate::settings::LoadReport;

pub const NEWER_VERSION: &str = "Your settings were saved by a newer version of Archductor. \
     Changes you make now will not be kept.";

/// Shown when settings could not be written to disk.
#[must_use]
pub fn not_saved(reason: &str) -> String {
    format!("Your settings could not be saved: {reason}")
}

/// What to tell the person about how reading their settings went, if
/// there is anything to tell.
#[must_use]
pub fn load_problem(report: &LoadReport) -> Option<String> {
    match report {
        LoadReport::NotStored
        | LoadReport::Fresh
        | LoadReport::Current
        | LoadReport::Migrated { .. } => None,
        LoadReport::Damaged { kept } => Some(format!(
            "Your settings file could not be read, so Archductor started with its \
             defaults. The old file was kept as {}.",
            kept.display()
        )),
        LoadReport::DamagedInPlace { path } => Some(format!(
            "Your settings file could not be read, so Archductor started with its \
             defaults. Changes you make now will not be kept. Fix or remove {}.",
            path.display()
        )),
        LoadReport::Newer { .. } => Some(NEWER_VERSION.to_owned()),
        LoadReport::Unreadable { path, reason } => Some(format!(
            "Your settings could not be opened, so changes you make now will not be \
             kept. {}: {reason}",
            path.display()
        )),
    }
}
