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
    body: String,
    done: Done,
}

#[derive(Default)]
struct Queue {
    waiting: Option<Waiting>,
    /// A timer is running and will write whatever is waiting when it fires.
    timer_set: bool,
    last_failed: bool,
}

struct FileStore {
    path: PathBuf,
    /// `None` only in tests, which fire the timer themselves.
    delay: Option<Duration>,
    /// Held across every write, so two writes never interleave and an older
    /// document can never land on top of a newer one.
    queue: Mutex<Queue>,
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
        Self::file(paths.state_dir.join(FILE_NAME))
    }

    fn with_delay(path: PathBuf, delay: Option<Duration>) -> Self {
        Self {
            file: Some(Arc::new(FileStore {
                path,
                delay,
                queue: Mutex::default(),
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
        queue.waiting = Some(Waiting {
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
        queue.waiting = None;
        file.write(&mut queue, &body)
    }

    /// What the timer does when it fires.
    #[cfg(test)]
    pub(super) fn fire_timer(&self) {
        if let Some(file) = &self.file {
            file.write_waiting();
        }
    }

    /// A file store whose timer only fires when a test says so.
    #[cfg(test)]
    pub(crate) fn file_without_timer(path: PathBuf) -> Self {
        Self::with_delay(path, None)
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
        let Some(waiting) = queue.waiting.take() else {
            return;
        };
        let outcome = self.write(&mut queue, &waiting.body);
        drop(queue);
        (waiting.done)(outcome);
    }

    fn write(&self, queue: &mut Queue, body: &str) -> SaveOutcome {
        match write_in_one_step(&self.path, body) {
            Ok(()) if std::mem::take(&mut queue.last_failed) => SaveOutcome::Recovered,
            Ok(()) => SaveOutcome::Saved,
            Err(source) => {
                queue.last_failed = true;
                SaveOutcome::Failed(PrefsError::Write {
                    path: self.path.display().to_string(),
                    source,
                })
            }
        }
    }
}

fn encode(prefs: &DevicePrefs) -> Result<String, PrefsError> {
    let mut body = serde_json::to_string_pretty(prefs)?;
    body.push('\n');
    Ok(body)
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
    let written = File::create(&staging)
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
