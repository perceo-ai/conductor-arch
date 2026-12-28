//! Where [`DevicePrefs`] are kept, and how they get there.
//!
//! - **Reading** never fails the app. A missing file means defaults. A file
//!   this build cannot use is never overwritten: a damaged one is moved
//!   aside and one from a newer build is left where it is. Either way
//!   [`Loaded::report`] says what happened, so the person is told.
//! - **Writing** replaces the file in one step, so a crash cannot leave half
//!   a file. [`PrefsStore::save_soon`] waits a moment and writes once however
//!   many changes arrived (a sidebar drag is hundreds); it never blocks the
//!   window. [`PrefsStore::save_now`] writes before it returns, for quitting.

mod load;

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::device::DevicePrefs;
use crate::os::flavor::Flavor;
use archductor_core::paths::AppPaths;

pub use load::{LoadReport, Loaded};

const FILE_NAME: &str = "rune-desktop-prefs.json";

/// How long [`PrefsStore::save_soon`] waits for more changes.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// Why preferences could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum PrefsError {
    #[error("could not write {path}: {source}")]
    Write { path: String, source: io::Error },
    #[error("could not encode preferences: {0}")]
    Encode(#[from] serde_json::Error),
}

/// How a save ended.
#[derive(Debug)]
pub enum SaveOutcome {
    Saved,
    /// Saved, and the save before this one had failed: whatever was wrong is
    /// fixed.
    Recovered,
    Failed(PrefsError),
}

type Done = Box<dyn FnOnce(SaveOutcome) + Send>;

/// The newest document waiting to be written, and who to tell.
struct Waiting {
    turn: u64,
    body: String,
    done: Done,
}

/// What `save_soon` touches. Never held while the disk is.
#[derive(Default)]
struct Queue {
    waiting: Option<Waiting>,
    /// A timer is running and will write whatever is waiting when it fires.
    timer_set: bool,
    /// Counts documents as they are handed over, so a write knows whether a
    /// newer one got to the disk first.
    next_turn: u64,
}

/// What a write touches. Held for the whole write.
#[derive(Default)]
struct Disk {
    /// The turn of the newest document written.
    written: Option<u64>,
    last_failed: bool,
}

struct FileStore {
    path: PathBuf,
    /// `None` only in tests, which fire the timer themselves.
    delay: Option<Duration>,
    /// Two locks, so the window never waits for the disk: `save_soon` takes
    /// only `queue`, and a write holds only `disk`.
    queue: Mutex<Queue>,
    /// Held across every write, so two writes never interleave. With the
    /// turn, it also keeps an older document from landing on a newer one.
    disk: Mutex<Disk>,
}

/// Where [`DevicePrefs`] are kept. Cheap to clone; clones share one file.
#[derive(Clone)]
pub struct PrefsStore {
    /// `None` keeps nothing: tests and headless renders, which must not read
    /// or write the person's real preferences.
    file: Option<Arc<FileStore>>,
}

impl std::fmt::Debug for PrefsStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.path() {
            Some(path) => write!(f, "PrefsStore({})", path.display()),
            None => f.write_str("PrefsStore(memory)"),
        }
    }
}

impl PrefsStore {
    /// A store that keeps nothing.
    #[must_use]
    pub const fn memory() -> Self {
        Self { file: None }
    }

    /// A store kept in the file at `path`.
    #[must_use]
    pub fn file(path: PathBuf) -> Self {
        Self::with_delay(path, Some(SAVE_DELAY))
    }

    /// The real file. It sits in Archductor's state directory, beside the
    /// state the CLI and the daemon keep, so it follows the same platform
    /// rules and the same `XDG_STATE_HOME` they do.
    #[must_use]
    pub fn for_paths(paths: &AppPaths) -> Self {
        Self::file(Flavor::CURRENT.state_dir(paths).join(FILE_NAME))
    }

    fn with_delay(path: PathBuf, delay: Option<Duration>) -> Self {
        Self {
            file: Some(Arc::new(FileStore {
                path,
                delay,
                queue: Mutex::default(),
                disk: Mutex::default(),
            })),
        }
    }

    /// The file this store writes, if it writes one.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.file.as_deref().map(|file| file.path.as_path())
    }

    /// Write `prefs` shortly, off the calling thread. Calls made while one
    /// is waiting replace it: only the newest document is written. `done`
    /// runs once, usually on another thread, when that write ends; the `done`
    /// of a replaced call never runs.
    pub fn save_soon(&self, prefs: &DevicePrefs, done: impl FnOnce(SaveOutcome) + Send + 'static) {
        let Some(file) = &self.file else {
            return;
        };
        let body = match encode(prefs) {
            Ok(body) => body,
            Err(error) => return done(SaveOutcome::Failed(error)),
        };
        let mut queue = file.queue();
        let turn = queue.take_turn();
        queue.waiting = Some(Waiting {
            turn,
            body,
            done: Box::new(done),
        });
        if std::mem::replace(&mut queue.timer_set, true) {
            return;
        }
        drop(queue);
        let Some(delay) = file.delay else {
            return;
        };
        let timer = Arc::clone(file);
        if rune::task::spawn_after("archductor save settings", delay, move || {
            timer.write_waiting();
        })
        .is_err()
        {
            // No timer to be had. A short stall beats a change that is lost.
            file.write_waiting();
        }
    }

    /// Write `prefs` before returning. Anything [`Self::save_soon`] had
    /// waiting is older than this and is dropped.
    #[must_use = "a failed save is only known from the outcome"]
    pub fn save_now(&self, prefs: &DevicePrefs) -> SaveOutcome {
        let Some(file) = &self.file else {
            return SaveOutcome::Saved;
        };
        let body = match encode(prefs) {
            Ok(body) => body,
            Err(error) => return SaveOutcome::Failed(error),
        };
        let mut queue = file.queue();
        let turn = queue.take_turn();
        queue.waiting = None;
        drop(queue);
        // `None` means a still newer document is already on disk: saved.
        file.write(turn, &body).unwrap_or(SaveOutcome::Saved)
    }

    /// What the timer does when it fires.
    #[cfg(test)]
    pub(crate) fn fire_timer(&self) {
        if let Some(file) = &self.file {
            file.write_waiting();
        }
    }

    /// What a timer does when it took its document before a newer one was
    /// saved but only reaches the disk after it: the race `turn` settles.
    #[cfg(test)]
    pub(super) fn write_out_of_turn(&self, prefs: &DevicePrefs) -> Option<SaveOutcome> {
        let file = self.file.as_deref()?;
        let (older, newer) = {
            let mut queue = file.queue();
            (queue.take_turn(), queue.take_turn())
        };
        let default = encode(&DevicePrefs::default()).ok()?;
        assert!(matches!(
            file.write(newer, &default),
            Some(SaveOutcome::Saved)
        ));
        file.write(older, &encode(prefs).ok()?)
    }

    /// A file store whose timer only fires when a test says so.
    #[cfg(test)]
    pub(crate) fn file_without_timer(path: PathBuf) -> Self {
        Self::with_delay(path, None)
    }
}

impl Queue {
    fn take_turn(&mut self) -> u64 {
        let turn = self.next_turn;
        self.next_turn += 1;
        turn
    }
}

impl FileStore {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        // A save that panicked must not stop every later save.
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_waiting(&self) {
        let mut queue = self.queue();
        queue.timer_set = false;
        let waiting = queue.waiting.take();
        drop(queue);
        let Some(waiting) = waiting else {
            return;
        };
        if let Some(outcome) = self.write(waiting.turn, &waiting.body) {
            (waiting.done)(outcome);
        }
    }

    /// Write the document handed over on `turn`, unless a newer one is
    /// already on disk: then there is nothing to do and nothing to report.
    fn write(&self, turn: u64, body: &str) -> Option<SaveOutcome> {
        let mut disk = self.disk.lock().unwrap_or_else(PoisonError::into_inner);
        if disk.written.is_some_and(|written| written > turn) {
            return None;
        }
        Some(match write_in_one_step(&self.path, body) {
            Ok(()) => {
                disk.written = Some(turn);
                if std::mem::take(&mut disk.last_failed) {
                    SaveOutcome::Recovered
                } else {
                    SaveOutcome::Saved
                }
            }
            Err(source) => {
                disk.last_failed = true;
                SaveOutcome::Failed(PrefsError::Write {
                    path: self.path.display().to_string(),
                    source,
                })
            }
        })
    }
}

fn encode(prefs: &DevicePrefs) -> Result<String, PrefsError> {
    let mut body = serde_json::to_string_pretty(prefs)?;
    body.push('\n');
    Ok(body)
}

/// A new, empty file that only this person's account can read: the
/// preferences hold messages that were typed and not sent.
fn create_private(path: &Path) -> io::Result<File> {
    let file = File::create(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

/// Write to a file beside `path`, flush it to disk, then rename it over
/// `path`. A reader sees the old file or the new one, never a mix.
fn write_in_one_step(path: &Path, body: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    // Named for this process, so two running copies of the app never write
    // the same staging file.
    let staging = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = create_private(&staging)
        .and_then(|mut file| {
            file.write_all(body.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&staging, path));
    if written.is_err() {
        let _ = fs::remove_file(&staging);
    }
    written
}

#[cfg(test)]
mod tests;
