//! Keeps what Archductor stores from growing without end.
//!
//! Once a day the daemon drops, unasked, what is left of workspaces that were
//! deleted or archived more than 30 days ago: logs of programs that ended and
//! answered questions, both more than 30 days old. Nothing of any other
//! workspace is touched, nor anything whose date is not known.
//!
//! A person can ask for more: the same from active workspaces, logs that
//! belong to no workspace there is, and the raw copies of what an agent's CLI sent. [`DiskCare::plan`] says beforehand
//! what goes. Messages, attachments, drafts, notes and files are not touched
//! either way.
//!
//! Deleting rows leaves holes inside the database file; the file itself only
//! shrinks when it is written afresh. That holds up everything else that
//! wants to write, so it runs only when a person asks, and only while no
//! agent works. After it, the daily pass hands back free pages by itself.

mod compact;
mod tidy;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::paths::AppPaths;
use crate::update_check::now_epoch_seconds;

/// How long a log, an answered question or a raw copy is kept.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A daemon that just started has better things to do.
const FIRST_PASS: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often to look whether the agents are done.
const LOOK_GAP: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskCareActivity {
    #[default]
    Idle,
    /// Dropping what is no longer needed.
    Cleaning,
    /// Cleaned, and waiting for the agents to finish so the database file
    /// can be written afresh.
    WaitingForAgents,
    /// Writing the database file afresh.
    Compacting,
}

/// What the last pass came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskCareResult {
    /// Epoch seconds.
    pub finished_at: u64,
    pub freed_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// What goes when a person asks for space back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskCarePlan {
    /// Nothing younger than this goes.
    pub older_than_days: u64,
    pub logs: u64,
    pub log_bytes: u64,
    /// Answered questions, which the conversations keep a record of.
    pub questions: u64,
    /// About how many raw copies of what an agent's CLI sent.
    pub raw_copies: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskCareStatus {
    pub database_bytes: u64,
    pub log_bytes: u64,
    pub activity: DiskCareActivity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<DiskCareResult>,
}

#[derive(Debug, Default)]
struct Inner {
    activity: DiskCareActivity,
    last: Option<DiskCareResult>,
    /// Someone asked for space back.
    asked: bool,
    closed: bool,
}

pub(crate) struct DiskCare {
    paths: AppPaths,
    inner: Mutex<Inner>,
    changed: Condvar,
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DiskCare {
    fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            inner: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    pub(crate) fn status(&self) -> DiskCareStatus {
        let (activity, last) = {
            let inner = lock(&self.inner);
            // Asked for, though the pass has not begun yet.
            let activity = match inner.activity {
                DiskCareActivity::Idle if inner.asked => DiskCareActivity::Cleaning,
                activity => activity,
            };
            (activity, inner.last.clone())
        };
        DiskCareStatus {
            database_bytes: database_bytes(&self.paths.database_path),
            log_bytes: tidy::bytes_under(&self.paths.logs_dir),
            activity,
            last,
        }
    }

    /// What [`Self::free_up`] would drop now.
    pub(crate) fn plan(&self) -> Result<DiskCarePlan> {
        tidy::plan(&self.paths, cutoff())
    }

    /// Ask for a pass now, ending with the database file written afresh. The
    /// work goes on in the background; [`Self::status`] follows it.
    pub(crate) fn free_up(&self) {
        lock(&self.inner).asked = true;
        self.changed.notify_all();
    }

    fn close(&self) {
        lock(&self.inner).closed = true;
        self.changed.notify_all();
    }

    fn open(&self) -> bool {
        !lock(&self.inner).closed
    }

    fn set(&self, activity: DiskCareActivity) {
        lock(&self.inner).activity = activity;
    }

    fn used(&self) -> u64 {
        database_bytes(&self.paths.database_path) + tidy::bytes_under(&self.paths.logs_dir)
    }

    /// Wait until `due` or until someone asks. Whether they did, or nothing
    /// when the daemon is stopping.
    fn next(&self, due: Instant) -> Option<bool> {
        let mut inner = lock(&self.inner);
        loop {
            if inner.closed {
                return None;
            }
            if std::mem::take(&mut inner.asked) {
                // Before the lock goes, so nobody sees an idle moment.
                inner.activity = DiskCareActivity::Cleaning;
                return Some(true);
            }
            let left = due.saturating_duration_since(Instant::now());
            if left.is_zero() {
                inner.activity = DiskCareActivity::Cleaning;
                return Some(false);
            }
            inner = self
                .changed
                .wait_timeout(inner, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// One pass. `asked` is whether a person wants the space back now.
    fn pass(&self, asked: bool, busy: &(dyn Fn() -> bool + Sync)) {
        let before = self.used();
        let outcome = self.clean(asked, busy);
        let freed_bytes = before.saturating_sub(self.used());
        match &outcome {
            Ok(()) => info!(freed_bytes, asked, "disk care finished"),
            Err(err) => warn!(error = %format!("{err:#}"), "disk care could not finish"),
        }
        let mut inner = lock(&self.inner);
        inner.activity = DiskCareActivity::Idle;
        inner.last = Some(DiskCareResult {
            finished_at: now_epoch_seconds(),
            freed_bytes,
            problem: outcome.err().map(|err| format!("{err:#}")),
        });
    }

    fn clean(&self, asked: bool, busy: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        let go_on = || self.open();
        let reach = if asked {
            tidy::Reach::All
        } else {
            tidy::Reach::Left
        };
        tidy::tidy(&self.paths, cutoff(), reach, &go_on)?;
        let database = &self.paths.database_path;
        if compact::shrinks_by_itself(database)? {
            return compact::hand_back_free_pages(database, &go_on);
        }
        if !asked {
            return Ok(());
        }
        while self.open() {
            if busy() {
                self.set(DiskCareActivity::WaitingForAgents);
                let inner = lock(&self.inner);
                let _ = self.changed.wait_timeout(inner, LOOK_GAP);
                continue;
            }
            self.set(DiskCareActivity::Compacting);
            // An agent that starts meanwhile goes first; this tries again.
            if compact::rewrite(database, &|| busy() || !self.open())? {
                break;
            }
        }
        Ok(())
    }
}

/// What is older than this may go, in epoch seconds.
fn cutoff() -> u64 {
    now_epoch_seconds().saturating_sub(KEEP.as_secs())
}

/// The database with what SQLite keeps beside it.
fn database_bytes(database: &Path) -> u64 {
    ["", "-wal"]
        .iter()
        .map(|suffix| {
            let mut path = database.as_os_str().to_os_string();
            path.push(suffix);
            std::fs::metadata(PathBuf::from(path)).map_or(0, |meta| meta.len())
        })
        .sum()
}

static DISK_CARE: OnceLock<Arc<DiskCare>> = OnceLock::new();

pub(crate) fn shared() -> Arc<DiskCare> {
    let made = || Arc::new(DiskCare::new(AppPaths::from_env()));
    Arc::clone(DISK_CARE.get_or_init(made))
}

/// Look after the disk until [`stop`]. `working` names the workspaces with an
/// agent in the middle of a turn.
pub(crate) fn watch(working: impl Fn() -> BTreeSet<String> + Send + Sync + 'static) {
    let care = shared();
    std::thread::spawn(move || {
        let mut due = Instant::now() + FIRST_PASS;
        while let Some(asked) = care.next(due) {
            care.pass(asked, &|| !working().is_empty());
            due = Instant::now() + EVERY;
        }
    });
}

/// The daemon is stopping, or about to become its updated self.
pub(crate) fn stop() {
    if let Some(care) = DISK_CARE.get() {
        care.close();
    }
}
