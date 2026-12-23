//! The app's own log file: what the window did and what went wrong, for a
//! bug report.
//!
//! One entry per line:
//!
//! ```text
//! 2026-12-22T09:14:03.512Z [open] opened the workspace folder in Cursor
//! ```
//!
//! Electron's `desktop.log` grew without bound and took any string as a
//! category. This one has a closed set of categories and rotates: when the
//! file would pass [`MAX_BYTES`] it becomes `rune-desktop.log.1`, the previous
//! `.1` becomes `.2`, and so on up to [`KEPT_FILES`] old files.
//!
//! Writing never fails the caller. A log that cannot be written is dropped.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use archductor_core::paths::AppPaths;

use super::flavor::Flavor;

/// The live log's file name, inside Archductor's log directory.
const FILE_NAME: &str = "rune-desktop.log";
/// The size at which the live file is rotated out.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// How many rotated files are kept beside the live one.
pub const KEPT_FILES: u32 = 3;

/// What an entry is about. A closed set, so a log can be filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// Starting, stopping, and anything about the app as a whole.
    App,
    /// The window: focus, minimize, maximize, close.
    Window,
    /// Opening links, files, folders and editors.
    Open,
    /// Programs the app runs itself: `git`, `gh`.
    Command,
    /// The connection to Archductor's background service.
    Service,
    /// Something failed and the app carried on.
    Error,
    /// A panic.
    Crash,
}

impl Category {
    const fn tag(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Window => "window",
            Self::Open => "open",
            Self::Command => "command",
            Self::Service => "service",
            Self::Error => "error",
            Self::Crash => "crash",
        }
    }
}

enum Sink {
    File(PathBuf),
    /// Kept in memory: tests and headless renders, which write no files.
    Memory(Vec<String>),
}

/// A handle to the log. Cheap to clone; every clone writes to the same place,
/// from any thread.
#[derive(Clone)]
pub struct Log {
    sink: Arc<Mutex<Sink>>,
}

impl Log {
    /// The real log file, in Archductor's log directory.
    #[must_use]
    pub fn for_paths(paths: &AppPaths) -> Self {
        Self::file(Flavor::CURRENT.logs_dir(paths).join(FILE_NAME))
    }

    /// A log at `path`.
    #[must_use]
    pub fn file(path: PathBuf) -> Self {
        Self::with(Sink::File(path))
    }

    /// A log that keeps its entries in memory and touches no file.
    #[must_use]
    pub fn memory() -> Self {
        Self::with(Sink::Memory(Vec::new()))
    }

    fn with(sink: Sink) -> Self {
        Self {
            sink: Arc::new(Mutex::new(sink)),
        }
    }

    /// Add an entry, stamped with the current time.
    pub fn write(&self, category: Category, message: &str) {
        self.write_at(SystemTime::now(), category, message);
    }

    fn write_at(&self, time: SystemTime, category: Category, message: &str) {
        let line = format!(
            "{} [{}] {}\n",
            timestamp(time),
            category.tag(),
            one_line(message)
        );
        // A thread that panicked while logging must not silence the log of
        // its own panic.
        let mut sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        match &mut *sink {
            Sink::Memory(lines) => lines.push(line),
            Sink::File(path) => {
                // The log is the place failures are reported, so its own
                // failure has nowhere to go.
                let _ = append(path, &line);
            }
        }
    }

    /// The entries of an in-memory log, oldest first. Empty for a file.
    #[must_use]
    pub fn entries(&self) -> Vec<String> {
        match &*self.sink.lock().unwrap_or_else(PoisonError::into_inner) {
            Sink::Memory(lines) => lines.clone(),
            Sink::File(_) => Vec::new(),
        }
    }
}

fn append(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let size = fs::metadata(path).map_or(0, |metadata| metadata.len());
    if size > 0 && size + line.len() as u64 > MAX_BYTES {
        rotate(path);
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line.as_bytes())
}

/// Shift `log.2` to `log.3`, `log.1` to `log.2`, and the live file to
/// `log.1`. The oldest file is overwritten. A step that fails is skipped: the
/// worst outcome is one file that keeps growing until the next rotation.
fn rotate(path: &Path) {
    for index in (1..KEPT_FILES).rev() {
        let _ = fs::rename(rotated(path, index), rotated(path, index + 1));
    }
    let _ = fs::rename(path, rotated(path, 1));
}

fn rotated(path: &Path, index: u32) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

/// An entry is one line, whatever the message holds.
fn one_line(message: &str) -> String {
    message
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// `time` as RFC 3339 in UTC, to the millisecond.
fn timestamp(time: SystemTime) -> String {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let seconds = since_epoch.as_secs();
    let (year, month, day) = civil_date(seconds / 86_400);
    let of_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60,
        since_epoch.subsec_millis()
    )
}

/// The calendar date `days` after 1970-01-01, by Howard Hinnant's
/// `civil_from_days`.
const fn civil_date(days: u64) -> (u64, u64, u64) {
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::{Category, KEPT_FILES, Log, MAX_BYTES, rotated, timestamp};

    fn scratch(name: &str) -> std::path::PathBuf {
        let directory =
            std::env::temp_dir().join(format!("archductor-rune-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        directory.join("logs").join("desktop.log")
    }

    #[test]
    fn timestamps_are_rfc_3339_utc() {
        let at =
            |seconds: u64, millis: u64| UNIX_EPOCH + Duration::from_millis(seconds * 1000 + millis);
        assert_eq!(timestamp(at(0, 0)), "1970-01-01T00:00:00.000Z");
        assert_eq!(timestamp(at(951_782_400, 7)), "2000-02-29T00:00:00.007Z");
        assert_eq!(
            timestamp(at(1_798_017_243, 512)),
            "2026-12-23T09:14:03.512Z"
        );
    }

    #[test]
    fn an_entry_is_one_line_with_its_category() {
        let log = Log::memory();
        log.write_at(UNIX_EPOCH, Category::Open, "opened\nthe folder");
        assert_eq!(
            log.entries(),
            ["1970-01-01T00:00:00.000Z [open] opened\\nthe folder\n"]
        );
    }

    #[test]
    fn entries_are_appended_and_the_directory_is_created() {
        let path = scratch("append");
        let log = Log::file(path.clone());
        log.write(Category::App, "started");
        log.clone().write(Category::Window, "focused");
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("[app] started"), "{lines:?}");
        assert!(lines[1].ends_with("[window] focused"), "{lines:?}");
    }

    #[test]
    fn a_full_file_rotates_and_old_files_are_capped() {
        let path = scratch("rotate");
        let log = Log::file(path.clone());
        let filler = "x".repeat(usize::try_from(MAX_BYTES).unwrap() / 2);
        // Each pair of entries fills the file; write enough to rotate more
        // times than files are kept.
        let rotations = KEPT_FILES + 2;
        for round in 0..=rotations * 2 {
            log.write(Category::App, &format!("{round} {filler}"));
        }
        assert!(std::fs::metadata(&path).unwrap().len() <= MAX_BYTES);
        for index in 1..=KEPT_FILES {
            let old = rotated(&path, index);
            assert!(old.exists(), "{} should be kept", old.display());
            assert!(std::fs::metadata(&old).unwrap().len() <= MAX_BYTES);
        }
        assert!(!rotated(&path, KEPT_FILES + 1).exists());
        // The newest entry is in the live file, the one before in `.1`.
        let newest = format!("[app] {} ", rotations * 2);
        assert!(std::fs::read_to_string(&path).unwrap().contains(&newest));
    }

    #[test]
    fn a_log_that_cannot_be_written_is_dropped_quietly() {
        let path = scratch("blocked");
        // The log directory's parent is a file, so nothing can be created.
        std::fs::create_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
        std::fs::write(path.parent().unwrap(), "in the way").unwrap();
        Log::file(path.clone()).write(Category::Error, "still running");
        assert!(!path.exists());
    }
}
