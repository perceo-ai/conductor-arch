//! App updates: the prompt, the row in Settings, and what is said when an
//! update is refused.
//!
//! One voice, which Electron's five strings did not have: a toast's first
//! line is a headline with no full stop; the line under it and every status
//! line is a sentence with one. Buttons say what pressing them does.

use crate::domain::updates::{FailureKind, Off, Progress};

// ---- The prompt ----

/// An update is downloaded and checked; restarting installs it.
#[must_use]
pub fn ready(version: &str) -> String {
    format!("Archductor {version} is ready to install")
}

pub const READY_DETAIL: &str = "Restarting takes a moment. Your agents keep their work.";
pub const RESTART: &str = "Restart to update";

/// An update exists, and this copy of the app cannot install it itself.
#[must_use]
pub fn available(version: &str) -> String {
    format!("Archductor {version} is available")
}

pub const AVAILABLE_DETAIL: &str =
    "This copy of Archductor does not replace itself. Download the new version to update.";
pub const DOWNLOAD: &str = "Download";

/// The person pressed the button while an agent was working.
pub const AGENTS_WORKING: &str = "An agent is working";
pub const AGENTS_WORKING_DETAIL: &str =
    "Archductor will offer the update again when every agent has stopped.";

// ---- The row in Settings ----

pub const CHECKING: &str = "Checking…";
pub const UP_TO_DATE: &str = "Archductor is up to date.";
pub const RESTARTING: &str = "Restarting…";

/// The status line while an update downloads.
#[must_use]
pub fn downloading(version: &str, progress: Option<Progress>) -> String {
    match progress.and_then(Progress::percent) {
        Some(percent) => format!("Downloading version {version}: {percent}%"),
        None => format!("Downloading version {version}…"),
    }
}

/// The status line for an update that waits on a restart.
#[must_use]
pub fn ready_status(version: &str) -> String {
    format!("Version {version} is ready to install.")
}

/// The status line for an update the person has to download.
#[must_use]
pub fn available_status(version: &str) -> String {
    format!("Version {version} is available.")
}

/// The version sentence, then why this copy does not update itself.
#[must_use]
pub fn version_then_off(version: &str, why: Off) -> String {
    format!("{version} {}", off(why))
}

/// Why this copy of the app does not look for updates.
#[must_use]
pub const fn off(why: Off) -> &'static str {
    match why {
        Off::DevelopmentBuild => {
            "This is a development build, so it does not update itself. Build it again to update."
        }
        Off::UnknownInstall => {
            "Archductor could not tell how it was installed, so it does not update itself. \
             Update it the way it was installed."
        }
    }
}

// ---- When an update does not happen ----

/// What happened, as a headline.
#[must_use]
pub const fn failure(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::CheckFailed => "Could not check for updates",
        FailureKind::NotTrusted => "The update was refused: it is not signed by Archductor",
        FailureKind::Damaged => "The update was refused: the download is damaged",
        FailureKind::Older => "The update was refused: it is older than this version",
        FailureKind::DownloadFailed => "The update could not be downloaded",
        FailureKind::InstallFailed => "The update could not be installed",
    }
}

/// What to do about it, as a sentence.
#[must_use]
pub const fn advice(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::CheckFailed | FailureKind::DownloadFailed => {
            "Check your connection. Archductor will try again later."
        }
        FailureKind::NotTrusted | FailureKind::Damaged | FailureKind::Older => {
            "Nothing was installed and this version keeps running. If it happens again, \
             download Archductor from its releases page."
        }
        FailureKind::InstallFailed => {
            "This version keeps running. Archductor will try again later."
        }
    }
}

/// A failure on one status line: the headline, then what the updater said.
#[must_use]
pub fn failure_status(kind: FailureKind, detail: &str) -> String {
    let detail = detail.trim().trim_end_matches('.');
    if detail.is_empty() {
        format!("{}.", failure(kind))
    } else {
        format!("{}. The updater said: {detail}.", failure(kind))
    }
}

#[cfg(test)]
mod tests {
    use super::{advice, downloading, failure, failure_status};
    use crate::domain::updates::{FailureKind, Progress};

    const KINDS: [FailureKind; 6] = [
        FailureKind::CheckFailed,
        FailureKind::NotTrusted,
        FailureKind::Damaged,
        FailureKind::Older,
        FailureKind::DownloadFailed,
        FailureKind::InstallFailed,
    ];

    #[test]
    fn headlines_have_no_full_stop_and_advice_has_one() {
        for kind in KINDS {
            assert!(!failure(kind).ends_with('.'), "{kind:?}");
            assert!(advice(kind).ends_with('.'), "{kind:?}");
        }
    }

    #[test]
    fn a_refused_update_says_nothing_was_installed() {
        for kind in KINDS.into_iter().filter(|kind| kind.is_refusal()) {
            assert!(failure(kind).contains("refused"), "{kind:?}");
            assert!(advice(kind).contains("Nothing was installed"), "{kind:?}");
        }
    }

    #[test]
    fn a_status_line_is_one_sentence_or_two_and_ends_once() {
        assert_eq!(
            failure_status(FailureKind::CheckFailed, ""),
            "Could not check for updates."
        );
        assert_eq!(
            failure_status(FailureKind::CheckFailed, "connection refused."),
            "Could not check for updates. The updater said: connection refused."
        );
    }

    #[test]
    fn a_download_shows_its_percent_when_the_size_is_known() {
        let half = Progress {
            received: 5,
            total: 10,
        };
        assert_eq!(
            downloading("1.1.0", Some(half)),
            "Downloading version 1.1.0: 50%"
        );
        assert_eq!(downloading("1.1.0", None), "Downloading version 1.1.0…");
    }
}
