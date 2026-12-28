//! Handing free pages of the database file back to the disk.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;

/// Free pages per step while the file shrinks by itself.
const PAGES: u32 = 1_000;
const BREATH: Duration = Duration::from_millis(10);
/// How soon a rewrite notices that it has to give way.
const LOOK_GAP: Duration = Duration::from_millis(200);
/// Left on the disk whatever a rewrite needs.
const SPARE_BYTES: u64 = 512 * 1024 * 1024;

/// SQLite's `auto_vacuum = INCREMENTAL`.
const INCREMENTAL: i64 = 2;

fn open(database: &Path) -> Result<Connection> {
    let conn =
        Connection::open(database).with_context(|| format!("open {}", database.display()))?;
    crate::storage::configure_workspace_db(&conn)?;
    Ok(conn)
}

fn number(conn: &Connection, pragma: &str) -> Result<i64> {
    Ok(conn.pragma_query_value(None, pragma, |row| row.get(0))?)
}

/// Whether the file can give back free pages in small steps. It can once it
/// was written afresh by [`rewrite`].
pub(super) fn shrinks_by_itself(database: &Path) -> Result<bool> {
    Ok(number(&open(database)?, "auto_vacuum")? == INCREMENTAL)
}

pub(super) fn hand_back_free_pages(database: &Path, go_on: &dyn Fn() -> bool) -> Result<()> {
    let conn = open(database)?;
    let mut free = number(&conn, "freelist_count")?;
    while free > 0 && go_on() {
        // One row per page, and a page is only freed when its row is read.
        let mut stmt = conn.prepare(&format!("PRAGMA incremental_vacuum({PAGES})"))?;
        let mut rows = stmt.query([])?;
        while rows.next()?.is_some() {}
        let left = number(&conn, "freelist_count")?;
        if left >= free {
            break;
        }
        free = left;
        std::thread::sleep(BREATH);
    }
    fold_in(&conn)
}

/// Write the whole file afresh, without its free pages. False when
/// `give_way` said to stop, which leaves the file as it was.
pub(super) fn rewrite(database: &Path, give_way: &(dyn Fn() -> bool + Sync)) -> Result<bool> {
    let conn = open(database)?;
    let pages = number(&conn, "page_count")? - number(&conn, "freelist_count")?;
    let content = u64::try_from(pages * number(&conn, "page_size")?).unwrap_or(0);
    // Once beside the file and once in its write-ahead log.
    let needed = content.saturating_mul(2).saturating_add(SPARE_BYTES);
    if let Some(free) = free_space(database) {
        ensure!(
            free >= needed,
            "not enough free disk space to compact the database: it needs {} MB, {} MB are free",
            needed / 1_048_576,
            free / 1_048_576
        );
    }

    let interrupt = conn.get_interrupt_handle();
    let done = AtomicBool::new(false);
    let gave_way = AtomicBool::new(false);
    let outcome = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                if give_way() {
                    gave_way.store(true, Ordering::SeqCst);
                    // Again each round: it does nothing before the work began.
                    interrupt.interrupt();
                }
                std::thread::park_timeout(LOOK_GAP);
            }
        });
        let outcome = conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;");
        done.store(true, Ordering::SeqCst);
        outcome
    });
    match outcome {
        Ok(()) => {
            fold_in(&conn)?;
            Ok(true)
        }
        Err(_) if gave_way.load(Ordering::SeqCst) => Ok(false),
        Err(err) => Err(err).context("compact the database"),
    }
}

/// Move the write-ahead log into the file and empty it. Somebody reading at
/// this moment only means it happens later.
fn fold_in(conn: &Connection) -> Result<()> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .context("fold in the write-ahead log")
}

#[cfg(unix)]
fn free_space(path: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(path).ok()?;
    Some(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(not(unix))]
fn free_space(_: &Path) -> Option<u64> {
    None
}
