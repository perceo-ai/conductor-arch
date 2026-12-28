//! Queue work a chat could not finish because the database refused it.
//!
//! A queue is normally looked at when something happens in its chat: a turn
//! ends, a session becomes ready, a message is queued. When the database stays
//! locked past its busy timeout, that one look fails, and nothing else may
//! happen in the chat for hours. The chat is noted here instead, and
//! `spawn_queue_retrier` in `server.rs` looks again.
//!
//! Only bookkeeping lives here, one entry per chat. A retry is a normal drain:
//! it reads the queue and the session afresh, and nothing is taken off the
//! queue or locked while it waits. It slows down but never gives up, because
//! giving up leaves the message just as stuck.

use crate::workspace::WorkspaceStore;
use anyhow::Result;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const FIRST_DELAY: Duration = Duration::from_secs(1);
const LONGEST_DELAY: Duration = Duration::from_secs(30);

/// Puts a message that was already off the queue back on it. Must do so in one
/// transaction: it is called again after an error, and a message half put back
/// would then be sent twice.
pub(crate) type PutBack = Box<dyn FnMut(&WorkspaceStore) -> Result<()> + Send>;

#[derive(Default)]
struct Entry {
    failures: u32,
    due: Option<Instant>,
    /// The queue itself could not be looked at, so the retry has to deliver.
    drain: bool,
    /// Messages in no table at all, oldest first.
    held: VecDeque<PutBack>,
    /// [`QueueRetries::take_held`] gave the messages out to be written, so for
    /// a moment they are neither here nor, visibly, in the queue.
    putting_back: bool,
}

/// Whether `err` says the database could not be used just now, which is worth
/// another try. Anything else, such as a message its table will never accept,
/// fails the same way every time, and retrying it would block the chat.
pub(crate) fn database_unavailable(err: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode;
    err.chain().any(|cause| {
        if let Some(err) = cause.downcast_ref::<rusqlite::Error>() {
            return matches!(
                err.sqlite_error_code(),
                Some(
                    ErrorCode::DatabaseBusy
                        | ErrorCode::DatabaseLocked
                        | ErrorCode::CannotOpen
                        | ErrorCode::SystemIoFailure
                        | ErrorCode::DiskFull
                        | ErrorCode::ReadOnly
                        | ErrorCode::OutOfMemory
                )
            );
        }
        cause.is::<std::io::Error>()
    })
}

/// The chats of one database that need another look.
#[derive(Default)]
pub(crate) struct QueueRetries {
    chats: Mutex<BTreeMap<i64, Entry>>,
}

/// A chat whose retry is due.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DueRetry {
    pub thread_id: i64,
    pub drain: bool,
}

impl QueueRetries {
    /// The one table for `db_path`. Session loops know their database but not
    /// the server's state, so this is how both reach the same table.
    pub(crate) fn of(db_path: &Path) -> Arc<Self> {
        static TABLES: OnceLock<Mutex<HashMap<PathBuf, Arc<QueueRetries>>>> = OnceLock::new();
        let mut tables = TABLES
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        Arc::clone(tables.entry(db_path.to_owned()).or_default())
    }

    fn chats(&self) -> MutexGuard<'_, BTreeMap<i64, Entry>> {
        self.chats.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// Keep a message that could not be put back until it can be.
    pub(crate) fn hold(&self, thread_id: i64, put_back: PutBack) {
        let mut chats = self.chats();
        let entry = chats.entry(thread_id).or_default();
        entry.held.push_back(put_back);
        entry
            .due
            .get_or_insert_with(|| Instant::now() + FIRST_DELAY);
    }

    pub(crate) fn take_held(&self, thread_id: i64) -> VecDeque<PutBack> {
        self.chats()
            .get_mut(&thread_id)
            .map(|entry| {
                entry.putting_back = !entry.held.is_empty();
                std::mem::take(&mut entry.held)
            })
            .unwrap_or_default()
    }

    /// Whether a message of this chat is still on its way back to the queue.
    /// Ask before reading the queue itself: a message leaves here only once
    /// the queue has it.
    pub(crate) fn is_holding(&self, thread_id: i64) -> bool {
        self.chats()
            .get(&thread_id)
            .is_some_and(|entry| entry.putting_back || !entry.held.is_empty())
    }

    /// End what [`Self::take_held`] began: `held` is what could not be put
    /// back, and stays ahead of anything held since.
    pub(crate) fn return_held(&self, thread_id: i64, mut held: VecDeque<PutBack>) {
        let mut chats = self.chats();
        let entry = chats.entry(thread_id).or_default();
        held.append(&mut entry.held);
        entry.held = held;
        entry.putting_back = false;
    }

    /// A look at the chat's queue failed: look again, later each time.
    pub(crate) fn failed(&self, thread_id: i64, drain: bool) {
        let mut chats = self.chats();
        let entry = chats.entry(thread_id).or_default();
        let delay = FIRST_DELAY
            .saturating_mul(1 << entry.failures.min(8))
            .min(LONGEST_DELAY);
        entry.failures = entry.failures.saturating_add(1);
        entry.drain |= drain;
        entry.due = Some(Instant::now() + delay);
    }

    /// The chat's queue was looked at. Whatever the look found, the next one
    /// comes from an ordinary event again, unless a message was held meanwhile.
    pub(crate) fn succeeded(&self, thread_id: i64) {
        let mut chats = self.chats();
        if let Some(entry) = chats.get_mut(&thread_id) {
            if entry.held.is_empty() {
                chats.remove(&thread_id);
            } else {
                entry.failures = 0;
                entry.drain = false;
                entry.due = Some(Instant::now() + FIRST_DELAY);
            }
        }
    }

    /// The chats to look at again as of `now`. Each stays noted until a look
    /// succeeds; one skipped because another drain is running comes up again.
    pub(crate) fn take_due(&self, now: Instant) -> Vec<DueRetry> {
        self.chats()
            .iter_mut()
            .filter(|(_, entry)| entry.due.is_some_and(|due| due <= now))
            .map(|(thread_id, entry)| {
                entry.due = Some(now + LONGEST_DELAY);
                DueRetry {
                    thread_id: *thread_id,
                    drain: entry.drain,
                }
            })
            .collect()
    }

    /// The chats with a message in memory only.
    pub(crate) fn holding(&self) -> Vec<i64> {
        self.chats()
            .iter()
            .filter(|(_, entry)| !entry.held.is_empty())
            .map(|(thread_id, _)| *thread_id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delay(retries: &QueueRetries, thread_id: i64, since: Instant) -> Duration {
        retries.chats()[&thread_id].due.unwrap() - since
    }

    #[test]
    fn retries_slow_down_but_never_stop_and_there_is_one_per_chat() {
        let retries = QueueRetries::default();
        let mut last = Duration::ZERO;
        for _ in 0..40 {
            let since = Instant::now();
            retries.failed(1, true);
            let next = delay(&retries, 1, since);
            assert!(next + Duration::from_millis(500) > last);
            assert!(next <= LONGEST_DELAY + Duration::from_secs(1));
            last = next;
        }
        assert!(last >= LONGEST_DELAY);

        let due = retries.take_due(Instant::now() + LONGEST_DELAY * 2);
        assert_eq!(
            due,
            [DueRetry {
                thread_id: 1,
                drain: true
            }]
        );
    }

    #[test]
    fn a_retry_waits_its_turn_and_ends_with_a_successful_look() {
        let retries = QueueRetries::default();
        retries.failed(1, true);
        assert!(retries.take_due(Instant::now()).is_empty());

        retries.succeeded(1);
        assert!(retries
            .take_due(Instant::now() + LONGEST_DELAY * 2)
            .is_empty());

        // A held message is not forgotten because the queue could be read.
        retries.hold(1, Box::new(|_| Ok(())));
        retries.succeeded(1);
        assert_eq!(retries.holding(), [1]);
        assert_eq!(
            retries.take_due(Instant::now() + LONGEST_DELAY * 2).len(),
            1
        );
    }
}
