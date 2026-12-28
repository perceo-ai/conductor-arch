//! Dropping what nothing reads any more.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use tracing::warn;
use walkdir::WalkDir;

use super::DiskCarePlan;
use crate::paths::AppPaths;

/// Rows per step. A step holds the write lock for a few milliseconds.
const STEP: i64 = 1_000;
/// Between two steps, for whoever else wants to write.
const BREATH: Duration = Duration::from_millis(10);

pub(super) fn bytes_under(directory: &Path) -> u64 {
    WalkDir::new(directory)
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.metadata().ok())
        .filter(fs::Metadata::is_file)
        .map(|meta| meta.len())
        .sum()
}

/// Which workspaces a pass may clean up after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// The daily pass, which nobody asked for: only what is left of
    /// workspaces that were deleted or archived longer ago than the cutoff.
    /// What has no known date stays.
    Left,
    /// A person was told what goes and said yes: active workspaces as well,
    /// and the raw copies.
    All,
}

/// True for a workspace row the daily pass may clean up after. `?1` is the
/// cutoff.
const LONG_ARCHIVED: &str = "(w.status = 'archived' AND w.archived_at IS NOT NULL
                              AND CAST(w.archived_at AS INTEGER) < ?1)";

/// Drop what is older than `cutoff` (epoch seconds), while `go_on` says so.
pub(super) fn tidy(
    paths: &AppPaths,
    cutoff: u64,
    reach: Reach,
    go_on: &dyn Fn() -> bool,
) -> Result<()> {
    let conn = open(paths)?;
    for log in old_logs(&conn, paths, cutoff, reach)? {
        drop_file(&log);
    }
    forget_missing_logs(&conn)?;
    conn.execute(
        &format!("DELETE FROM provider_interactions WHERE {}", settled(reach)),
        [cutoff.cast_signed()],
    )
    .context("drop answered questions")?;
    if reach == Reach::All {
        raw_copies(&conn, cutoff, go_on)?;
    }
    Ok(())
}

/// What [`tidy`] would drop for a person who asks. Changes nothing.
pub(super) fn plan(paths: &AppPaths, cutoff: u64) -> Result<DiskCarePlan> {
    let conn = open(paths)?;
    let logs = old_logs(&conn, paths, cutoff, Reach::All)?;
    let size = |path: &PathBuf| fs::metadata(path).map_or(0, |meta| meta.len());
    let questions: i64 = conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM provider_interactions WHERE {}",
            settled(Reach::All)
        ),
        [cutoff.cast_signed()],
        |row| row.get(0),
    )?;
    Ok(DiskCarePlan {
        older_than_days: super::KEEP.as_secs() / (24 * 60 * 60),
        logs: logs.len() as u64,
        log_bytes: logs.iter().map(size).sum(),
        questions: u64::try_from(questions).unwrap_or(0),
        raw_copies: old_raw_copies(&conn, cutoff)?,
    })
}

fn open(paths: &AppPaths) -> Result<Connection> {
    let conn = Connection::open(&paths.database_path)
        .with_context(|| format!("open {}", paths.database_path.display()))?;
    crate::storage::migrate_workspace_db(&conn)?;
    Ok(conn)
}

/// Questions an agent asked that were settled. The conversation keeps its own
/// record of them; only open ones are ever read from here.
///
/// By itself a pass goes by the chat a question was asked in. The name of a
/// workspace changes and is given out again, and so is the number of a chat,
/// so a question older than its chat belongs to one that is gone.
fn settled(reach: Reach) -> String {
    let old = "status != 'pending'
               AND CAST(COALESCE(consumed_at, resolved_at, created_at) AS INTEGER) < ?1";
    match reach {
        Reach::All => old.to_owned(),
        Reach::Left => format!(
            "{old} AND EXISTS (SELECT 1 FROM chat_threads t
                               JOIN workspaces w ON w.id = t.workspace_id
                               WHERE t.id = provider_interactions.thread_id
                                 AND CAST(provider_interactions.created_at AS INTEGER)
                                     >= CAST(t.created_at AS INTEGER)
                                 AND {LONG_ARCHIVED})"
        ),
    }
}

/// About how many raw copies are older than `cutoff`. They are numbered in
/// the order they came, so a few looks find the first recent one; counting
/// would read gigabytes.
fn old_raw_copies(conn: &Connection, cutoff: u64) -> Result<u64> {
    let ends: (Option<i64>, Option<i64>) = conn.query_row(
        "SELECT (SELECT MIN(id) FROM provider_event_raw_payloads),
                (SELECT MAX(id) FROM provider_event_raw_payloads)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (Some(first), Some(last)) = ends else {
        return Ok(0);
    };
    let mut at = conn.prepare(
        "SELECT CAST(created_at AS INTEGER) < ?2 FROM provider_event_raw_payloads
         WHERE id >= ?1 ORDER BY id LIMIT 1",
    )?;
    // The newest always stays, so it counts as recent.
    let (mut low, mut high) = (first, last);
    while low < high {
        let middle = low + (high - low) / 2;
        if at.query_row(params![middle, cutoff.cast_signed()], |row| row.get(0))? {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Ok(u64::try_from(low - first).unwrap_or(0))
}

/// Every message as the agent's CLI sent it, kept to look into a fault. What
/// a conversation shows comes from `provider_events`, which stays.
///
/// The newest row always stays: the next one is numbered after it.
fn raw_copies(conn: &Connection, cutoff: u64, go_on: &dyn Fn() -> bool) -> Result<()> {
    while go_on() {
        let dropped = conn
            .execute(
                "DELETE FROM provider_event_raw_payloads
                 WHERE id IN (SELECT id FROM provider_event_raw_payloads ORDER BY id LIMIT ?2)
                   AND CAST(created_at AS INTEGER) < ?1
                   AND id < (SELECT MAX(id) FROM provider_event_raw_payloads)",
                params![cutoff.cast_signed(), STEP],
            )
            .context("drop raw copies")?;
        if i64::try_from(dropped).unwrap_or(STEP) < STEP {
            break;
        }
        std::thread::sleep(BREATH);
    }
    Ok(())
}

fn modified(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

fn drop_file(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        warn!(path = %path.display(), error = %err, "an old log could not be deleted");
    }
}

/// The log files to drop. Only `.log` files inside the directory of logs, and
/// the log of the retired desktop app, are ever listed.
fn old_logs(
    conn: &Connection,
    paths: &AppPaths,
    cutoff: u64,
    reach: Reach,
) -> Result<Vec<PathBuf>> {
    let old = |path: &Path| modified(path).is_some_and(|at| at < cutoff);
    let is_log = |path: &Path| path.extension().is_some_and(|extension| extension == "log");
    let mut logs: BTreeSet<PathBuf> = finished_logs(conn, cutoff, reach)?
        .into_iter()
        .chain(logs_of_deleted_workspaces(conn, cutoff, reach)?)
        .filter(|path| path.starts_with(&paths.logs_dir) && is_log(path) && old(path))
        .collect();

    // The log of the desktop app before this one, which nothing writes to.
    let retired = paths.state_dir.join("desktop.log");
    if old(&retired) {
        logs.insert(retired);
    }

    if reach == Reach::Left {
        return Ok(logs.into_iter().collect());
    }

    // Logs no process knows, of workspaces deleted before that was written
    // down. When that was is not known, so they go only when a person asks. A
    // database younger than a log knows nothing about it, so that one is left alone;
    // it may belong to another install that shares the directory.
    let Some(since) = first_seen(conn)? else {
        return Ok(logs.into_iter().collect());
    };
    let in_use = directories_in_use(conn, &paths.logs_dir)?;
    let orphans = WalkDir::new(&paths.logs_dir)
        .min_depth(2)
        .max_depth(2)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|path| {
            is_log(path)
                && path.parent().is_some_and(|parent| !in_use.contains(parent))
                && modified(path).is_some_and(|at| at >= since)
                && old(path)
        });
    logs.extend(orphans);
    Ok(logs.into_iter().collect())
}

/// Logs of processes that ended before `cutoff`, except the newest of each
/// kind in a workspace, which can still be opened, and the log of a session
/// whose conversation was recorded nowhere else. A log that a process which
/// stays names as well, stays with it.
fn finished_logs(conn: &Connection, cutoff: u64, reach: Reach) -> Result<Vec<PathBuf>> {
    let spared = match reach {
        Reach::All => String::new(),
        Reach::Left => format!(
            "AND EXISTS (SELECT 1 FROM workspaces w
                         WHERE w.id = p.workspace_id AND {LONG_ARCHIVED})"
        ),
    };
    let mut stmt = conn.prepare(&format!(
        "WITH done AS (
           SELECT p.id, p.log_path FROM processes p
           WHERE p.status != 'running'
             AND CAST(p.ended_at AS INTEGER) < ?1
             AND p.id < (SELECT MAX(newer.id) FROM processes newer
                         WHERE newer.workspace_id = p.workspace_id AND newer.kind = p.kind)
             AND (p.kind != 'session'
                  OR EXISTS (SELECT 1 FROM provider_events e WHERE e.process_id = p.id)
                  OR EXISTS (SELECT 1 FROM session_events e WHERE e.process_id = p.id))
             {spared}
         )
         SELECT log_path FROM done
         WHERE log_path NOT IN (SELECT log_path FROM processes
                                WHERE id NOT IN (SELECT id FROM done))"
    ))?;
    let paths = stmt
        .query_map([cutoff.cast_signed()], |row| row.get::<_, String>(0))?
        .map(|path| path.map(PathBuf::from))
        .collect::<rusqlite::Result<_>>()
        .context("list the logs of finished processes")?;
    Ok(paths)
}

/// Logs whose workspace was deleted, by the exact paths written down when that
/// happened. A path a process names again belongs to that process.
fn logs_of_deleted_workspaces(
    conn: &Connection,
    cutoff: u64,
    reach: Reach,
) -> Result<Vec<PathBuf>> {
    let mut stmt = conn.prepare(
        "SELECT log_path FROM deleted_workspace_logs
         WHERE (?2 OR CAST(deleted_at AS INTEGER) < ?1)
           AND log_path NOT IN (SELECT log_path FROM processes)",
    )?;
    let paths = stmt
        .query_map(params![cutoff.cast_signed(), reach == Reach::All], |row| {
            row.get::<_, String>(0)
        })?
        .map(|path| path.map(PathBuf::from))
        .collect::<rusqlite::Result<_>>()
        .context("list the logs of deleted workspaces")?;
    Ok(paths)
}

/// Logs that are gone need no date any more.
fn forget_missing_logs(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT log_path FROM deleted_workspace_logs")?;
    let known: Vec<String> = stmt
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for path in known {
        if matches!(Path::new(&path).try_exists(), Ok(false)) {
            conn.execute(
                "DELETE FROM deleted_workspace_logs WHERE log_path = ?1",
                [path],
            )?;
        }
    }
    Ok(())
}

/// The directories of logs that belong to a workspace there still is, by its
/// name or by a log one of its processes wrote before it was renamed.
fn directories_in_use(conn: &Connection, logs_dir: &Path) -> Result<HashSet<PathBuf>> {
    let mut names = conn.prepare("SELECT name FROM workspaces")?;
    let mut in_use: HashSet<PathBuf> = names
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|name| name.map(|name| logs_dir.join(name)))
        .collect::<rusqlite::Result<_>>()
        .context("list the workspaces")?;
    let mut logs = conn.prepare("SELECT log_path FROM processes")?;
    for log in logs.query_map([], |row| row.get::<_, String>(0))? {
        in_use.extend(Path::new(&log?).parent().map(Path::to_path_buf));
    }
    Ok(in_use)
}

/// When this database was first used, in epoch seconds.
fn first_seen(conn: &Connection) -> Result<Option<u64>> {
    let at: Option<i64> = conn.query_row(
        "SELECT MIN(CAST(created_at AS INTEGER)) FROM repositories",
        [],
        |row| row.get(0),
    )?;
    Ok(at.and_then(|at| u64::try_from(at).ok()))
}
