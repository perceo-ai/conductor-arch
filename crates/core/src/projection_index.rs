//! A durable, indexed copy of each chat's projected timeline.
//!
//! `GetChatProjection` used to rebuild the whole projection on every pull and
//! then cut the newest window out of it. A long chat (60k provider events,
//! 3k top-level rows) is far past the in-memory cache's byte budget, so every
//! refresh re-read and re-parsed 165 MB of JSON — about 0.6 s warm and 1.1 s
//! cold — to send 150 rows.
//!
//! This module keeps the final, filtered rows in SQLite instead, one per card
//! (`chat_projection_rows`, keyed by thread and canonical item id), with the
//! flags a window needs indexed:
//!
//! * roots by `(thread_id, is_root, sequence, id)`, so the newest `limit`
//!   top-level rows are an index range;
//! * children by `(thread_id, parent_id)`, so a kept row's descendants are a
//!   recursive walk.
//!
//! ## Keeping it current
//!
//! Triggers on `provider_events` bump a per-thread `version` on every insert,
//! update and delete, in the writer's own transaction, and — for threads being
//! indexed (`tracking = 1`) — log the changed event id. A window is served only
//! when `indexed_version = version` and the row format matches, so a write that
//! did not update the rows (an older binary, a bulk SQL delete) makes the index
//! a miss rather than wrong.
//!
//! The event store calls [`apply_pending`] inside the same transaction as the
//! event write. It recomputes only the cards whose events changed: a card's
//! merged state depends only on the events that share its id, so it is rebuilt
//! from those events with the same merge code the full projection uses
//! ([`crate::provider_projection::merge_chat_projection_records`]). The
//! cross-card rules are then patched locally:
//!
//! * background-task folds — the `Agent` card a task folds into is refinished
//!   from its own events plus each task that folds into it;
//! * echoed user messages — the run of user rows between the two assistant
//!   rows around a change is re-evaluated;
//! * retry notices — one is visible only while no visible row is newer;
//! * nesting — a row is a root when it is visible and its parent is not.
//!
//! Anything the local patch cannot prove correct (a fold chain) rolls back to a
//! savepoint and marks the thread for a full rebuild; the event write itself
//! still commits.
//!
//! ## Building
//!
//! A full build never runs on the request path. A miss serves the in-memory
//! projection as before and queues the thread for the background worker
//! ([`schedule_rebuild`]). The worker turns tracking on, reads the events and
//! the version in one read snapshot, builds the rows with the canonical
//! projection code, and replaces the thread's rows in one write transaction —
//! replaying any changes logged after its snapshot — so a reader sees either
//! the old complete index or the new complete one, never a partial build.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::archcar::protocol::{ArchcarProjectionImage, ArchcarProjectionItem};
use crate::provider_events::ProviderEventRecord;
use crate::provider_projection::{
    apply_background_fold, drop_echoed_user_messages, drop_settled_retries, finish_projection,
    merge_chat_projection_records, provider_projection_item_id,
    provider_projection_item_is_relevant_chat_event, ProjectionRenderClass, ProviderProjectionItem,
    ProviderProjectionStatus,
};

/// Bump whenever the projection, the chat filters, or the row layout change:
/// rows written under another format are a miss and get rebuilt.
pub(crate) const FORMAT: i64 = 4;

/// Tables, indexes and triggers. Run by the workspace schema migration.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS chat_projection_state (
  thread_id INTEGER PRIMARY KEY,
  version INTEGER NOT NULL DEFAULT 0,
  indexed_version INTEGER,
  format INTEGER,
  tracking INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS chat_projection_changes (
  thread_id INTEGER NOT NULL,
  version INTEGER NOT NULL,
  event_id INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_chat_projection_changes
  ON chat_projection_changes(thread_id, version);

CREATE TABLE IF NOT EXISTS chat_projection_sources (
  thread_id INTEGER NOT NULL,
  event_id INTEGER NOT NULL,
  item_id TEXT NOT NULL,
  PRIMARY KEY (thread_id, event_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_chat_projection_sources_item
  ON chat_projection_sources(thread_id, item_id);

CREATE TABLE IF NOT EXISTS chat_projection_rows (
  thread_id INTEGER NOT NULL,
  id TEXT NOT NULL,
  sequence INTEGER NOT NULL,
  parent_id TEXT,
  render_class TEXT NOT NULL,
  user_body TEXT,
  fold_into TEXT,
  fold_sequence INTEGER,
  fold_hidden INTEGER NOT NULL DEFAULT 0,
  echo INTEGER NOT NULL DEFAULT 0,
  relevant INTEGER NOT NULL DEFAULT 0,
  active INTEGER NOT NULL DEFAULT 0,
  visible INTEGER NOT NULL DEFAULT 0,
  is_root INTEGER NOT NULL DEFAULT 0,
  is_active INTEGER NOT NULL DEFAULT 0,
  item_json TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (thread_id, id)
);
CREATE INDEX IF NOT EXISTS idx_chat_projection_roots
  ON chat_projection_rows(thread_id, is_root, sequence, id);
CREATE INDEX IF NOT EXISTS idx_chat_projection_children
  ON chat_projection_rows(thread_id, parent_id);
CREATE INDEX IF NOT EXISTS idx_chat_projection_folds
  ON chat_projection_rows(thread_id, fold_into) WHERE fold_into IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_chat_projection_turns
  ON chat_projection_rows(thread_id, sequence, id)
  WHERE render_class IN ('user_chat', 'assistant_chat');
CREATE INDEX IF NOT EXISTS idx_chat_projection_active
  ON chat_projection_rows(thread_id) WHERE is_active = 1;
CREATE INDEX IF NOT EXISTS idx_chat_projection_visible
  ON chat_projection_rows(thread_id, sequence, id) WHERE visible = 1;
CREATE INDEX IF NOT EXISTS idx_chat_projection_retries
  ON chat_projection_rows(thread_id, sequence, id) WHERE render_class = 'retry_card';

CREATE TRIGGER IF NOT EXISTS chat_projection_event_insert
AFTER INSERT ON provider_events WHEN NEW.chat_thread_id IS NOT NULL
BEGIN
  INSERT INTO chat_projection_state(thread_id, version) VALUES (NEW.chat_thread_id, 1)
    ON CONFLICT(thread_id) DO UPDATE SET version = version + 1;
  INSERT INTO chat_projection_changes(thread_id, version, event_id)
    SELECT thread_id, version, NEW.id FROM chat_projection_state
    WHERE thread_id = NEW.chat_thread_id AND tracking = 1;
END;

CREATE TRIGGER IF NOT EXISTS chat_projection_event_update_old
AFTER UPDATE ON provider_events
WHEN OLD.chat_thread_id IS NOT NULL AND OLD.chat_thread_id IS NOT NEW.chat_thread_id
BEGIN
  INSERT INTO chat_projection_state(thread_id, version) VALUES (OLD.chat_thread_id, 1)
    ON CONFLICT(thread_id) DO UPDATE SET version = version + 1;
  INSERT INTO chat_projection_changes(thread_id, version, event_id)
    SELECT thread_id, version, OLD.id FROM chat_projection_state
    WHERE thread_id = OLD.chat_thread_id AND tracking = 1;
END;

CREATE TRIGGER IF NOT EXISTS chat_projection_event_update_new
AFTER UPDATE ON provider_events WHEN NEW.chat_thread_id IS NOT NULL
BEGIN
  INSERT INTO chat_projection_state(thread_id, version) VALUES (NEW.chat_thread_id, 1)
    ON CONFLICT(thread_id) DO UPDATE SET version = version + 1;
  INSERT INTO chat_projection_changes(thread_id, version, event_id)
    SELECT thread_id, version, NEW.id FROM chat_projection_state
    WHERE thread_id = NEW.chat_thread_id AND tracking = 1;
END;

CREATE TRIGGER IF NOT EXISTS chat_projection_event_delete
AFTER DELETE ON provider_events WHEN OLD.chat_thread_id IS NOT NULL
BEGIN
  INSERT INTO chat_projection_state(thread_id, version) VALUES (OLD.chat_thread_id, 1)
    ON CONFLICT(thread_id) DO UPDATE SET version = version + 1;
  INSERT INTO chat_projection_changes(thread_id, version, event_id)
    SELECT thread_id, version, OLD.id FROM chat_projection_state
    WHERE thread_id = OLD.chat_thread_id AND tracking = 1;
END;

CREATE TRIGGER IF NOT EXISTS chat_projection_thread_delete
AFTER DELETE ON chat_threads
BEGIN
  DELETE FROM chat_projection_rows WHERE thread_id = OLD.id;
  DELETE FROM chat_projection_sources WHERE thread_id = OLD.id;
  DELETE FROM chat_projection_changes WHERE thread_id = OLD.id;
  DELETE FROM chat_projection_state WHERE thread_id = OLD.id;
END;

CREATE TRIGGER IF NOT EXISTS chat_projection_thread_insert
AFTER INSERT ON chat_threads
BEGIN
  DELETE FROM chat_projection_rows WHERE thread_id = NEW.id;
  DELETE FROM chat_projection_sources WHERE thread_id = NEW.id;
  DELETE FROM chat_projection_changes WHERE thread_id = NEW.id;
  DELETE FROM chat_projection_state WHERE thread_id = NEW.id;
END;
";

/// A window served from the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IndexedWindow {
    pub(crate) items: Vec<ArchcarProjectionItem>,
    pub(crate) total_top_level: usize,
    pub(crate) active_subagent_count: usize,
    pub(crate) leading_user_turn: bool,
}

/// The chat-visible cards of a finished projection, in order: echoed user
/// messages dropped, then the rows the chat never shows filtered out, then the
/// retry notices whose wait is over. The one definition both the in-memory
/// path and the index build from.
pub(crate) fn chat_timeline_items(
    items: Vec<ProviderProjectionItem>,
) -> Vec<ProviderProjectionItem> {
    drop_settled_retries(
        drop_echoed_user_messages(items)
            .into_iter()
            .filter(provider_projection_item_is_relevant_chat_event)
            .collect(),
    )
}

/// The wire form of a projected card.
pub(crate) fn archcar_projection_item(item: ProviderProjectionItem) -> ArchcarProjectionItem {
    ArchcarProjectionItem {
        id: item.id,
        sequence: item.sequence,
        render_class: item.render_class.as_str().to_owned(),
        role_label: item.render_class.role_label().to_owned(),
        title: item.title,
        body: item.body,
        status: item.status.as_str().to_owned(),
        stream_state: item.stream_state.as_str().to_owned(),
        timeline_seq: item.timeline_seq,
        parent_id: item.parent_id,
        background_agent: item.background_agent,
        images: item
            .images
            .into_iter()
            .map(|image| ArchcarProjectionImage {
                media_type: image.media_type,
                bytes: image.bytes,
            })
            .collect(),
        origin: item.origin,
        unread: false,
        exit_code: item.exit_code,
        background_task: item.background_task,
    }
}

/// Counted by `active_subagent_count`: a subagent still working.
fn is_active_card(item: &ProviderProjectionItem) -> bool {
    item.status == ProviderProjectionStatus::Running
        && (item.background_agent
            || item.render_class == ProjectionRenderClass::NestedTranscriptCard
            || (item.render_class == ProjectionRenderClass::SubagentCard
                && item.parent_id.as_deref().unwrap_or_default().is_empty()))
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// The newest `limit` top-level rows of a thread and everything nested under
/// them, or `None` when the thread's index is missing or stale.
///
/// Everything is read in one transaction, so the counts and the rows come from
/// the same snapshot. Takes no write lock.
pub(crate) fn load_window(
    conn: &mut Connection,
    thread_id: i64,
    limit: usize,
) -> Result<Option<IndexedWindow>> {
    let tx = conn.transaction()?;
    let valid: bool = tx
        .query_row(
            "SELECT indexed_version IS version AND format IS ?2 AND indexed_version IS NOT NULL
             FROM chat_projection_state WHERE thread_id = ?1",
            params![thread_id, FORMAT],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if !valid {
        return Ok(None);
    }
    let total: i64 = tx.query_row(
        "SELECT COUNT(*) FROM chat_projection_rows WHERE thread_id = ?1 AND is_root = 1",
        [thread_id],
        |row| row.get(0),
    )?;
    let active: i64 = tx.query_row(
        "SELECT COUNT(*) FROM chat_projection_rows WHERE thread_id = ?1 AND is_active = 1",
        [thread_id],
        |row| row.get(0),
    )?;
    let total_top_level = usize::try_from(total)?;
    let leading_user_turn = if limit == 0 || limit >= total_top_level {
        false
    } else {
        // The oldest kept root; any user row among the roots before it means
        // the window starts after the conversation's first turn.
        let (sequence, id): (i64, String) = tx.query_row(
            "SELECT sequence, id FROM chat_projection_rows
             WHERE thread_id = ?1 AND is_root = 1
             ORDER BY sequence DESC, id DESC LIMIT 1 OFFSET ?2",
            params![thread_id, i64::try_from(limit - 1)?],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        tx.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM chat_projection_rows
                WHERE thread_id = ?1 AND is_root = 1 AND (sequence, id) < (?2, ?3)
                  AND render_class = 'user_chat'
             )",
            params![thread_id, sequence, id],
            |row| row.get(0),
        )?
    };
    let items = {
        let mut stmt = tx.prepare_cached(
            // `CROSS JOIN` fixes the join order: the planner otherwise walked
            // every row of the thread per kept row (11 s on a 56k-card chat,
            // against about 1 ms this way).
            "WITH RECURSIVE
                roots(id) AS (
                    SELECT id FROM chat_projection_rows
                    WHERE thread_id = ?1 AND is_root = 1
                    ORDER BY sequence DESC, id DESC LIMIT ?2
                ),
                kept(id) AS (
                    SELECT id FROM roots
                    UNION
                    SELECT child.id FROM kept
                    CROSS JOIN chat_projection_rows AS child
                      ON child.thread_id = ?1 AND child.parent_id = kept.id
                    WHERE child.visible = 1 AND child.id != kept.id
                )
             SELECT row.item_json FROM kept
             CROSS JOIN chat_projection_rows AS row ON row.thread_id = ?1 AND row.id = kept.id
             ORDER BY row.sequence, row.id",
        )?;
        let json = stmt
            .query_map(
                params![thread_id, i64::try_from(limit).unwrap_or(i64::MAX)],
                |row| row.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        json.iter()
            .map(|item| serde_json::from_str(item).map_err(Into::into))
            .collect::<Result<Vec<ArchcarProjectionItem>>>()?
    };
    tx.commit()?;
    Ok(Some(IndexedWindow {
        items,
        total_top_level,
        active_subagent_count: usize::try_from(active)?,
        leading_user_turn,
    }))
}

// ---------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------

/// One card's row, as the build and the incremental path both write it.
struct Row {
    id: String,
    sequence: i64,
    parent_id: Option<String>,
    render_class: &'static str,
    user_body: Option<String>,
    fold_into: Option<String>,
    fold_sequence: Option<i64>,
    fold_hidden: bool,
    echo: bool,
    relevant: bool,
    active: bool,
    item_json: String,
}

fn user_body(item: &ProviderProjectionItem) -> Option<String> {
    (item.render_class == ProjectionRenderClass::UserChat).then(|| item.body.trim().to_owned())
}

fn item_json(item: &ProviderProjectionItem) -> Result<String> {
    Ok(serde_json::to_string(&archcar_projection_item(
        item.clone(),
    ))?)
}

/// Rows for a whole thread, from the canonical projection code.
fn build_rows(records: &[ProviderEventRecord]) -> Result<Vec<Row>> {
    let merged = merge_chat_projection_records(records.iter());
    let ids: HashSet<&str> = merged.items.iter().map(|item| item.id.as_str()).collect();
    let folds: HashMap<String, (String, u64)> = merged
        .folds
        .iter()
        .map(|fold| (fold.task.clone(), (fold.agent.clone(), fold.sequence)))
        .collect();
    let hidden: HashSet<String> = merged
        .folds
        .iter()
        .filter(|fold| ids.contains(fold.agent.as_str()))
        .map(|fold| fold.task.clone())
        .collect();
    let bases: HashMap<String, ProviderProjectionItem> = merged
        .items
        .iter()
        .map(|item| (item.id.clone(), item.clone()))
        .collect();
    let finished = finish_projection(merged);
    let kept: HashSet<String> = drop_echoed_user_messages(finished.clone())
        .into_iter()
        .map(|item| item.id)
        .collect();
    let mut rows = Vec::with_capacity(bases.len());
    let mut finished_by_id: HashMap<String, ProviderProjectionItem> = finished
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();
    for (id, base) in bases {
        let fold_hidden = hidden.contains(&id);
        let item = finished_by_id.remove(&id).unwrap_or(base);
        let (fold_into, fold_sequence) = match folds.get(&id) {
            Some((agent, sequence)) => (Some(agent.clone()), Some(*sequence as i64)),
            None => (None, None),
        };
        rows.push(Row {
            sequence: item.sequence as i64,
            parent_id: item.parent_id.clone(),
            render_class: item.render_class.as_str(),
            user_body: user_body(&item),
            fold_into,
            fold_sequence,
            fold_hidden,
            echo: !fold_hidden && !kept.contains(&id),
            relevant: provider_projection_item_is_relevant_chat_event(&item),
            active: is_active_card(&item),
            item_json: item_json(&item)?,
            id,
        });
    }
    Ok(rows)
}

/// Rows whose `visible`, `is_root` and `is_active` follow from the others.
fn insert_rows(conn: &Connection, thread_id: i64, rows: &[Row]) -> Result<()> {
    let mut insert = conn.prepare_cached(
        "INSERT INTO chat_projection_rows (
            thread_id, id, sequence, parent_id, render_class, user_body, fold_into,
            fold_sequence, fold_hidden, echo, relevant, active, visible, item_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                   NOT ?9 AND NOT ?10 AND ?11, ?13)",
    )?;
    for row in rows {
        insert.execute(params![
            thread_id,
            row.id,
            row.sequence,
            row.parent_id,
            row.render_class,
            row.user_body,
            row.fold_into,
            row.fold_sequence,
            row.fold_hidden,
            row.echo,
            row.relevant,
            row.active,
            row.item_json,
        ])?;
    }
    hide_settled_retries(conn, thread_id)?;
    conn.execute(
        "UPDATE chat_projection_rows AS r SET
            is_root = r.visible AND (
                r.parent_id IS NULL OR r.parent_id = r.id OR NOT EXISTS (
                    SELECT 1 FROM chat_projection_rows AS p
                    WHERE p.thread_id = r.thread_id AND p.id = r.parent_id AND p.visible = 1
                )
            ),
            is_active = r.visible AND r.active
         WHERE r.thread_id = ?1",
        [thread_id],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Incremental maintenance, inside the event writer's transaction
// ---------------------------------------------------------------------------

/// Bring every indexed thread with logged changes up to date. Called by the
/// event store inside the transaction that wrote the events.
///
/// Never fails the caller's write for an index problem it can recover from:
/// a thread whose changes cannot be applied is marked for a full rebuild.
pub(crate) fn apply_pending(conn: &Connection) -> Result<()> {
    let threads = {
        let mut stmt = conn.prepare_cached(
            "SELECT DISTINCT c.thread_id FROM chat_projection_changes AS c
             JOIN chat_projection_state AS s ON s.thread_id = c.thread_id
             WHERE s.indexed_version IS NOT NULL",
        )?;
        let rows = stmt
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for thread_id in threads {
        apply_thread(conn, thread_id)?;
    }
    Ok(())
}

fn apply_thread(conn: &Connection, thread_id: i64) -> Result<()> {
    let state: Option<(Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT indexed_version, format FROM chat_projection_state WHERE thread_id = ?1",
            [thread_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((Some(_), format)) = state else {
        return Ok(());
    };
    if format != Some(FORMAT) {
        invalidate(conn, thread_id)?;
        return Ok(());
    }
    let events = {
        let mut stmt = conn.prepare_cached(
            "SELECT DISTINCT event_id FROM chat_projection_changes WHERE thread_id = ?1",
        )?;
        let rows = stmt
            .query_map([thread_id], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    conn.execute_batch("SAVEPOINT chat_projection_apply")?;
    match apply_events(conn, thread_id, &events) {
        Ok(()) => {
            conn.execute(
                "DELETE FROM chat_projection_changes WHERE thread_id = ?1",
                [thread_id],
            )?;
            conn.execute(
                "UPDATE chat_projection_state SET indexed_version = version WHERE thread_id = ?1",
                [thread_id],
            )?;
            conn.execute_batch("RELEASE chat_projection_apply")?;
        }
        Err(error) => {
            conn.execute_batch("ROLLBACK TO chat_projection_apply; RELEASE chat_projection_apply")?;
            tracing::debug!(thread_id, %error, "chat projection index needs a rebuild");
            invalidate(conn, thread_id)?;
        }
    }
    Ok(())
}

/// Mark a thread's rows unusable until the next full build. The rows stay;
/// the build replaces them.
fn invalidate(conn: &Connection, thread_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE chat_projection_state SET indexed_version = NULL, tracking = 0
         WHERE thread_id = ?1",
        [thread_id],
    )?;
    conn.execute(
        "DELETE FROM chat_projection_changes WHERE thread_id = ?1",
        [thread_id],
    )?;
    Ok(())
}

/// Hide every visible retry notice that a newer visible row has followed.
/// The index form of [`drop_settled_retries`].
fn hide_settled_retries(conn: &Connection, thread_id: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE chat_projection_rows AS r SET visible = 0
         WHERE r.thread_id = ?1 AND r.render_class = 'retry_card' AND r.visible = 1
           AND EXISTS (
             SELECT 1 FROM chat_projection_rows AS n
             WHERE n.thread_id = r.thread_id AND n.visible = 1
               AND (n.sequence, n.id) > (r.sequence, r.id)
           )",
    )?
    .execute([thread_id])?;
    Ok(())
}

/// The retry notices a change elsewhere in the chat can show or hide: those
/// on show, and the newest, which returns if what followed it went away.
fn unsettled_retries(conn: &Connection, thread_id: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM chat_projection_rows
         WHERE thread_id = ?1 AND render_class = 'retry_card' AND visible = 1
         UNION
         SELECT id FROM (
             SELECT id FROM chat_projection_rows
             WHERE thread_id = ?1 AND render_class = 'retry_card'
             ORDER BY sequence DESC, id DESC LIMIT 1
         )",
    )?;
    let rows = stmt
        .query_map([thread_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn load_record(conn: &Connection, event_id: i64) -> Result<Option<ProviderEventRecord>> {
    let mut stmt = conn.prepare_cached(&crate::provider_events::provider_event_select_sql(
        "WHERE id = ?1",
    ))?;
    Ok(stmt
        .query_row([event_id], crate::provider_events::row_to_provider_event)
        .optional()?)
}

/// The events of one card. The `+` keeps the planner on the rowid lookups:
/// given the chat-thread index it walked every event of the chat instead.
fn load_item_records(
    conn: &Connection,
    thread_id: i64,
    item_id: &str,
) -> Result<Vec<ProviderEventRecord>> {
    let mut stmt = conn.prepare_cached(&crate::provider_events::provider_event_select_sql(
        "WHERE id IN (
            SELECT event_id FROM chat_projection_sources WHERE thread_id = ?1 AND item_id = ?2
         ) AND +chat_thread_id = ?1
         ORDER BY received_sequence ASC, id ASC",
    ))?;
    let rows = stmt
        .query_map(
            params![thread_id, item_id],
            crate::provider_events::row_to_provider_event,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// A card merged from its own events, with the fold it names.
struct Base {
    item: ProviderProjectionItem,
    fold: Option<(String, u64)>,
}

fn merge_item(conn: &Connection, thread_id: i64, item_id: &str) -> Result<Option<Base>> {
    let records = load_item_records(conn, thread_id, item_id)?;
    if records.is_empty() {
        return Ok(None);
    }
    let merged = merge_chat_projection_records(records.iter());
    let mut items = merged.items;
    if items.len() != 1 {
        bail!("{} cards from the events of {item_id}", items.len());
    }
    let item = items.pop().expect("one card");
    if item.id != item_id {
        bail!("events of {item_id} merged into {}", item.id);
    }
    let fold = merged
        .folds
        .into_iter()
        .next()
        .map(|fold| (fold.agent, fold.sequence));
    Ok(Some(Base { item, fold }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Meta {
    sequence: i64,
    render_class: String,
    user_body: Option<String>,
    fold_into: Option<String>,
    fold_hidden: bool,
}

fn meta(conn: &Connection, thread_id: i64, id: &str) -> Result<Option<Meta>> {
    let mut stmt = conn.prepare_cached(
        "SELECT sequence, render_class, user_body, fold_into, fold_hidden
         FROM chat_projection_rows WHERE thread_id = ?1 AND id = ?2",
    )?;
    Ok(stmt
        .query_row(params![thread_id, id], |row| {
            Ok(Meta {
                sequence: row.get(0)?,
                render_class: row.get(1)?,
                user_body: row.get(2)?,
                fold_into: row.get(3)?,
                fold_hidden: row.get(4)?,
            })
        })
        .optional()?)
}

fn tasks_folding_into(conn: &Connection, thread_id: i64, agent: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM chat_projection_rows
         WHERE thread_id = ?1 AND fold_into = ?2
         ORDER BY fold_sequence, id",
    )?;
    let rows = stmt
        .query_map(params![thread_id, agent], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn is_turn_class(class: &str) -> bool {
    class == "user_chat" || class == "assistant_chat"
}

fn apply_events(conn: &Connection, thread_id: i64, events: &[i64]) -> Result<()> {
    // Which cards the changed events belonged to, and belong to now.
    let mut affected = BTreeSet::<String>::new();
    for &event_id in events {
        let old: Option<String> = conn
            .query_row(
                "SELECT item_id FROM chat_projection_sources WHERE thread_id = ?1 AND event_id = ?2",
                params![thread_id, event_id],
                |row| row.get(0),
            )
            .optional()?;
        let new = load_record(conn, event_id)?
            .filter(|record| record.chat_thread_id == Some(thread_id))
            .map(|record| provider_projection_item_id(&record));
        if old != new {
            match &new {
                Some(item_id) => conn.execute(
                    "INSERT INTO chat_projection_sources (thread_id, event_id, item_id)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(thread_id, event_id) DO UPDATE SET item_id = excluded.item_id",
                    params![thread_id, event_id, item_id],
                )?,
                None => conn.execute(
                    "DELETE FROM chat_projection_sources WHERE thread_id = ?1 AND event_id = ?2",
                    params![thread_id, event_id],
                )?,
            };
        }
        affected.extend(old);
        affected.extend(new);
    }
    update_items(conn, thread_id, &affected)
}

fn update_items(conn: &Connection, thread_id: i64, affected: &BTreeSet<String>) -> Result<()> {
    // Old state of every card this can touch, for deciding what moved.
    let mut before = HashMap::<String, Option<Meta>>::new();
    let remember =
        |conn: &Connection, before: &mut HashMap<String, Option<Meta>>, id: &str| -> Result<()> {
            if !before.contains_key(id) {
                before.insert(id.to_owned(), meta(conn, thread_id, id)?);
            }
            Ok(())
        };

    // 1. Re-merge each affected card from its own events and write its
    //    structural columns. Derived columns are filled in below.
    let mut bases = HashMap::<String, ProviderProjectionItem>::new();
    for id in affected {
        remember(conn, &mut before, id)?;
        match merge_item(conn, thread_id, id)? {
            None => {
                conn.execute(
                    "DELETE FROM chat_projection_rows WHERE thread_id = ?1 AND id = ?2",
                    params![thread_id, id],
                )?;
            }
            Some(Base { item, fold }) => {
                let (fold_into, fold_sequence) = match fold {
                    Some((agent, sequence)) => (Some(agent), Some(sequence as i64)),
                    None => (None, None),
                };
                conn.execute(
                    "INSERT INTO chat_projection_rows (
                        thread_id, id, sequence, parent_id, render_class, fold_into, fold_sequence
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(thread_id, id) DO UPDATE SET
                        sequence = excluded.sequence, parent_id = excluded.parent_id,
                        render_class = excluded.render_class, fold_into = excluded.fold_into,
                        fold_sequence = excluded.fold_sequence",
                    params![
                        thread_id,
                        id,
                        item.sequence as i64,
                        item.parent_id,
                        item.render_class.as_str(),
                        fold_into,
                        fold_sequence,
                    ],
                )?;
                bases.insert(id.clone(), item);
            }
        }
    }

    // 2. Finish every card whose final form can have changed: the affected
    //    ones, the agents they fold into (before and after), and the tasks
    //    folding into an affected agent, whose hidden state follows it.
    let mut finish = BTreeSet::<String>::new();
    for id in affected {
        finish.insert(id.clone());
        if let Some(Some(meta)) = before.get(id) {
            finish.extend(meta.fold_into.clone());
        }
        if let Some(now) = meta(conn, thread_id, id)? {
            finish.extend(now.fold_into);
        }
        finish.extend(tasks_folding_into(conn, thread_id, id)?);
    }
    for id in &finish {
        remember(conn, &mut before, id)?;
        let Some(row) = meta(conn, thread_id, id)? else {
            continue;
        };
        let tasks = tasks_folding_into(conn, thread_id, id)?;
        if row.fold_into.as_deref() == Some(id.as_str())
            || (row.fold_into.is_some() && !tasks.is_empty())
        {
            bail!("background fold chain at {id}");
        }
        let mut item = match bases.remove(id) {
            Some(item) => item,
            None => match merge_item(conn, thread_id, id)? {
                Some(base) => base.item,
                None => bail!("card {id} has a row but no events"),
            },
        };
        for task in &tasks {
            if !tasks_folding_into(conn, thread_id, task)?.is_empty() {
                bail!("background fold chain at {task}");
            }
            let Some(task_item) = merge_item(conn, thread_id, task)? else {
                bail!("card {task} has a row but no events");
            };
            apply_background_fold(&mut item, &task_item.item);
        }
        let fold_hidden = match &row.fold_into {
            Some(agent) => meta(conn, thread_id, agent)?.is_some(),
            None => false,
        };
        conn.execute(
            "UPDATE chat_projection_rows SET
                user_body = ?3, fold_hidden = ?4, relevant = ?5, active = ?6, item_json = ?7,
                -- Only a user row can be an echo; one that stopped being a
                -- user row is not re-walked by the echo pass.
                echo = echo AND render_class = 'user_chat'
             WHERE thread_id = ?1 AND id = ?2",
            params![
                thread_id,
                id,
                user_body(&item),
                fold_hidden,
                provider_projection_item_is_relevant_chat_event(&item),
                is_active_card(&item),
                item_json(&item)?,
            ],
        )?;
    }

    // 3. Echoed user messages: re-evaluate the turn around every user or
    //    assistant card that appeared, vanished, moved or changed text.
    let mut touched: BTreeSet<String> = finish.clone();
    touched.extend(affected.iter().cloned());
    let mut echo_positions = BTreeSet::<(i64, String)>::new();
    for id in &touched {
        let old = before.get(id).cloned().flatten();
        let new = meta(conn, thread_id, id)?;
        if old == new {
            continue;
        }
        for state in [&old, &new].into_iter().flatten() {
            if is_turn_class(&state.render_class) {
                echo_positions.insert((state.sequence, id.clone()));
            }
        }
    }
    for (sequence, id) in &echo_positions {
        touched.extend(recompute_echoes(conn, thread_id, *sequence, id)?);
    }

    // 4. Visibility, then nesting for each touched card and its children. Any
    //    change can settle a retry notice, so those are always among them.
    touched.extend(unsettled_retries(conn, thread_id)?);
    for id in &touched {
        conn.execute(
            "UPDATE chat_projection_rows
             SET visible = NOT fold_hidden AND NOT echo AND relevant
             WHERE thread_id = ?1 AND id = ?2",
            params![thread_id, id],
        )?;
    }
    hide_settled_retries(conn, thread_id)?;
    // Two statements rather than `id = ? OR parent_id = ?`, which the planner
    // answered by walking the whole thread.
    for key in ["id", "parent_id"] {
        let mut refresh_roots = conn.prepare_cached(&format!(
            "UPDATE chat_projection_rows AS r SET
                is_root = r.visible AND (
                    r.parent_id IS NULL OR r.parent_id = r.id OR NOT EXISTS (
                        SELECT 1 FROM chat_projection_rows AS p
                        WHERE p.thread_id = r.thread_id AND p.id = r.parent_id AND p.visible = 1
                    )
                ),
                is_active = r.visible AND r.active
             WHERE r.thread_id = ?1 AND r.{key} = ?2"
        ))?;
        for id in &touched {
            refresh_roots.execute(params![thread_id, id])?;
        }
    }
    Ok(())
}

/// Re-run the echo rule over the turns on either side of `(sequence, id)`:
/// from the last assistant row before it to the first assistant row after it.
/// Returns the user rows whose flag changed.
fn recompute_echoes(
    conn: &Connection,
    thread_id: i64,
    sequence: i64,
    id: &str,
) -> Result<Vec<String>> {
    let start: Option<(i64, String)> = conn
        .query_row(
            "SELECT sequence, id FROM chat_projection_rows
             WHERE thread_id = ?1 AND render_class IN ('user_chat', 'assistant_chat')
               AND render_class = 'assistant_chat' AND fold_hidden = 0
               AND (sequence, id) < (?2, ?3)
             ORDER BY sequence DESC, id DESC LIMIT 1",
            params![thread_id, sequence, id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (start_sequence, start_id) = start.unwrap_or((i64::MIN, String::new()));
    let mut stmt = conn.prepare_cached(
        "SELECT sequence, id, render_class, user_body, echo FROM chat_projection_rows
         WHERE thread_id = ?1 AND render_class IN ('user_chat', 'assistant_chat')
           AND fold_hidden = 0 AND (sequence, id) > (?2, ?3)
         ORDER BY sequence, id",
    )?;
    let mut rows = stmt.query(params![thread_id, start_sequence, start_id])?;
    let mut bodies = Vec::<String>::new();
    let mut changed = Vec::<(String, bool)>::new();
    while let Some(row) = rows.next()? {
        let row_sequence: i64 = row.get(0)?;
        let row_id: String = row.get(1)?;
        let class: String = row.get(2)?;
        if class == "assistant_chat" {
            if (row_sequence, row_id.as_str()) > (sequence, id) {
                break;
            }
            bodies.clear();
            continue;
        }
        let body: String = row.get::<_, Option<String>>(3)?.unwrap_or_default();
        let was_echo: bool = row.get(4)?;
        let echo = !body.is_empty() && bodies.contains(&body);
        if !echo {
            bodies.push(body);
        }
        if echo != was_echo {
            changed.push((row_id, echo));
        }
    }
    drop(rows);
    for (row_id, echo) in &changed {
        conn.execute(
            "UPDATE chat_projection_rows SET echo = ?3 WHERE thread_id = ?1 AND id = ?2",
            params![thread_id, row_id, echo],
        )?;
    }
    Ok(changed.into_iter().map(|(id, _)| id).collect())
}

// ---------------------------------------------------------------------------
// Full builds, off the request path
// ---------------------------------------------------------------------------

/// What a rebuild did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rebuild {
    /// The index was current already.
    Current,
    /// Logged changes were applied to an existing index.
    CaughtUp,
    /// The thread's rows were built from scratch.
    Built,
    /// Tracking was switched off while the build ran; nothing was published.
    Abandoned,
}

fn open(db_path: &Path) -> Result<Connection> {
    let conn = Connection::open(db_path)?;
    crate::storage::migrate_workspace_db(&conn)?;
    Ok(conn)
}

/// Bring one thread's index up to date: apply logged changes when there is a
/// usable index, otherwise build it from the thread's events.
pub(crate) fn rebuild_thread(db_path: &Path, thread_id: i64) -> Result<Rebuild> {
    let mut conn = open(db_path)?;
    {
        let tx = crate::storage::begin_write_transaction(&mut conn)?;
        let state: Option<(i64, Option<i64>, Option<i64>)> = tx
            .query_row(
                "SELECT version, indexed_version, format FROM chat_projection_state
                 WHERE thread_id = ?1",
                [thread_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some((version, Some(indexed), Some(FORMAT))) = state {
            if version == indexed {
                return Ok(Rebuild::Current);
            }
            apply_thread(&tx, thread_id)?;
            let caught_up: bool = tx.query_row(
                "SELECT indexed_version IS version FROM chat_projection_state WHERE thread_id = ?1",
                [thread_id],
                |row| row.get(0),
            )?;
            tx.commit()?;
            if caught_up {
                return Ok(Rebuild::CaughtUp);
            }
        } else {
            tx.commit()?;
        }
    }

    // Start logging changes before taking the snapshot, so every write after
    // the snapshot is in the log.
    {
        let tx = crate::storage::begin_write_transaction(&mut conn)?;
        tx.execute(
            "INSERT INTO chat_projection_state (thread_id, version, tracking) VALUES (?1, 0, 1)
             ON CONFLICT(thread_id) DO UPDATE SET tracking = 1",
            [thread_id],
        )?;
        tx.commit()?;
    }
    let (version, records) = {
        let tx = conn.transaction()?;
        let version: i64 = tx.query_row(
            "SELECT version FROM chat_projection_state WHERE thread_id = ?1",
            [thread_id],
            |row| row.get(0),
        )?;
        let records = {
            let mut stmt = tx.prepare(&crate::provider_events::provider_event_select_sql(
                "WHERE chat_thread_id = ?1 ORDER BY received_sequence ASC, id ASC",
            ))?;
            let rows = stmt
                .query_map([thread_id], crate::provider_events::row_to_provider_event)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        tx.commit()?;
        (version, records)
    };
    let rows = build_rows(&records)?;
    let sources: Vec<(i64, String)> = records
        .iter()
        .map(|record| (record.id, provider_projection_item_id(record)))
        .collect();
    drop(records);

    let tx = crate::storage::begin_write_transaction(&mut conn)?;
    let tracking: bool = tx
        .query_row(
            "SELECT tracking FROM chat_projection_state WHERE thread_id = ?1",
            [thread_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if !tracking {
        return Ok(Rebuild::Abandoned);
    }
    tx.execute(
        "DELETE FROM chat_projection_rows WHERE thread_id = ?1",
        [thread_id],
    )?;
    tx.execute(
        "DELETE FROM chat_projection_sources WHERE thread_id = ?1",
        [thread_id],
    )?;
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO chat_projection_sources (thread_id, event_id, item_id) VALUES (?1, ?2, ?3)",
        )?;
        for (event_id, item_id) in &sources {
            insert.execute(params![thread_id, event_id, item_id])?;
        }
    }
    insert_rows(&tx, thread_id, &rows)?;
    tx.execute(
        "DELETE FROM chat_projection_changes WHERE thread_id = ?1 AND version <= ?2",
        params![thread_id, version],
    )?;
    tx.execute(
        "UPDATE chat_projection_state SET indexed_version = ?2, format = ?3 WHERE thread_id = ?1",
        params![thread_id, version, FORMAT],
    )?;
    // Changes committed after the snapshot.
    apply_thread(&tx, thread_id)?;
    tx.commit()?;
    Ok(Rebuild::Built)
}

/// Forget half-finished builds a previous process left behind, so their change
/// logs stop growing. Writes only when there is something to clear.
///
/// `tracking = 1 AND indexed_version IS NULL` also matches a build that is
/// live right now in this process -- scheduled or running on the worker
/// below. Clearing one of those mid-flight makes `rebuild_thread` see
/// `tracking = false` and discard its own work as `Rebuild::Abandoned`, so
/// the chat stays on the slow fallback until some other build happens to
/// finish. [`in_flight_thread_ids`] is this process's own record of which
/// threads are mid-build (queued or running on the worker); only threads
/// outside that set -- necessarily left behind by an earlier process -- are
/// cleared here.
///
/// [`in_flight_thread_ids`] is read *after* the `SELECT` below, not before.
/// Queued-membership brackets the `tracking = 1` write: `schedule_rebuild`
/// adds a thread to the queue before anything sets its row to `tracking = 1`,
/// and the worker only removes it once `rebuild_thread` returns. So any row
/// this `SELECT` can see as stale was already either queued or fully built by
/// the time the `SELECT` ran -- reading `in_flight_thread_ids` afterward is
/// guaranteed to still find it queued if it's a build racing this cleanup.
/// Reading it first left a gap: a build that got queued and wrote its
/// `tracking = 1` row in between the stale snapshot and the `SELECT` looked
/// abandoned and was cleared out from under it.
pub(crate) fn clear_abandoned_builds(db_path: &Path) -> Result<()> {
    clear_abandoned_builds_with(db_path, || {})
}

/// `clear_abandoned_builds` with a hook a test can use to land a build's
/// queue entry in the gap between the stale-id `SELECT` and the
/// `in_flight_thread_ids` read -- the exact window the ordering above is
/// there to close. Production always passes a no-op.
fn clear_abandoned_builds_with(
    db_path: &Path,
    between_select_and_live_read: impl FnOnce(),
) -> Result<()> {
    let mut conn = open(db_path)?;
    let stale_ids: Vec<i64> = {
        let mut stmt = conn.prepare(
            "SELECT thread_id FROM chat_projection_state
             WHERE tracking = 1 AND indexed_version IS NULL",
        )?;
        let rows = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        rows
    };
    between_select_and_live_read();
    let live = in_flight_thread_ids(db_path);
    let stale_ids: Vec<i64> = stale_ids
        .into_iter()
        .filter(|thread_id| !live.contains(thread_id))
        .collect();
    if stale_ids.is_empty() {
        return Ok(());
    }
    let tx = crate::storage::begin_write_transaction(&mut conn)?;
    {
        let mut delete_changes =
            tx.prepare_cached("DELETE FROM chat_projection_changes WHERE thread_id = ?1")?;
        let mut clear_tracking = tx.prepare_cached(
            "UPDATE chat_projection_state SET tracking = 0
             WHERE thread_id = ?1 AND tracking = 1 AND indexed_version IS NULL",
        )?;
        for thread_id in &stale_ids {
            delete_changes.execute(params![thread_id])?;
            clear_tracking.execute(params![thread_id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// The background worker
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Queue {
    pending: VecDeque<(PathBuf, i64)>,
    queued: HashSet<(PathBuf, i64)>,
    running: bool,
}

fn queue() -> &'static (Mutex<Queue>, Condvar) {
    static QUEUE: OnceLock<(Mutex<Queue>, Condvar)> = OnceLock::new();
    QUEUE.get_or_init(|| (Mutex::new(Queue::default()), Condvar::new()))
}

/// Threads of `db_path` that this process has mid-build right now: queued
/// for the worker or popped off the queue and currently running
/// [`rebuild_thread`]. An entry stays in `Queue::queued` for exactly that
/// whole span -- [`schedule_rebuild`] inserts it before the worker ever sees
/// it, and the worker only removes it after `rebuild_thread` returns -- so
/// this is a precise, cheap (no SQLite) answer to "is this thread's build
/// mine right now".
fn in_flight_thread_ids(db_path: &Path) -> HashSet<i64> {
    let (lock, _ready) = queue();
    let Ok(queue) = lock.lock() else {
        return HashSet::new();
    };
    queue
        .queued
        .iter()
        .filter(|(path, _)| path == db_path)
        .map(|(_, thread_id)| *thread_id)
        .collect()
}

/// Queue a thread for the background worker. Never blocks on SQLite.
pub(crate) fn schedule_rebuild(db_path: &Path, thread_id: i64) {
    let key = (db_path.to_path_buf(), thread_id);
    let (lock, ready) = queue();
    let Ok(mut queue) = lock.lock() else {
        return;
    };
    if queue.queued.insert(key.clone()) {
        queue.pending.push_back(key);
        ready.notify_one();
    }
    if !queue.running {
        queue.running = true;
        if let Err(error) = std::thread::Builder::new()
            .name("chat-projection-index".to_owned())
            .spawn(worker)
        {
            queue.running = false;
            tracing::warn!(%error, "could not start the chat projection index worker");
        }
    }
}

/// Queue a rebuild, then wait until that queued rebuild has finished or the
/// timeout expires.
///
/// Used by a windowed request on an index miss: doing the full projection on
/// the request thread while the worker builds the same thread doubles the cold
/// first-open cost. Waiting lets the request serve the indexed window when the
/// worker wins quickly, while still falling back if it does not.
pub(crate) fn schedule_rebuild_and_wait(db_path: &Path, thread_id: i64, timeout: Duration) -> bool {
    schedule_rebuild(db_path, thread_id);
    let key = (db_path.to_path_buf(), thread_id);
    let deadline = std::time::Instant::now() + timeout;
    let (lock, ready) = queue();
    let Ok(mut queue) = lock.lock() else {
        return false;
    };
    if let Some(position) = queue.pending.iter().position(|queued| queued == &key) {
        if let Some(queued) = queue.pending.remove(position) {
            queue.pending.push_front(queued);
            ready.notify_one();
        }
    }
    while queue.queued.contains(&key) {
        let now = std::time::Instant::now();
        if now >= deadline {
            return false;
        }
        let Ok((guard, _)) = ready.wait_timeout(queue, deadline - now) else {
            return false;
        };
        queue = guard;
    }
    true
}

fn worker() {
    let (lock, ready) = queue();
    loop {
        let next = {
            let Ok(mut queue) = lock.lock() else {
                return;
            };
            loop {
                if let Some(next) = queue.pending.pop_front() {
                    break next;
                }
                let Ok((guard, timeout)) = ready.wait_timeout(queue, Duration::from_secs(60))
                else {
                    return;
                };
                queue = guard;
                if timeout.timed_out() && queue.pending.is_empty() {
                    queue.running = false;
                    return;
                }
            }
        };
        let (db_path, thread_id) = &next;
        let started = std::time::Instant::now();
        match rebuild_thread(db_path, *thread_id) {
            Ok(outcome) => tracing::debug!(
                thread_id,
                ?outcome,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "chat projection index refreshed"
            ),
            Err(error) => {
                tracing::warn!(thread_id, %error, "could not build the chat projection index")
            }
        }
        if let Ok(mut queue) = lock.lock() {
            queue.queued.remove(&next);
            ready.notify_all();
        }
    }
}

#[cfg(test)]
mod tests;
