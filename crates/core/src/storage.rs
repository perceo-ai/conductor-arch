use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(15);

#[cfg(test)]
thread_local! {
    /// A shorter wait for the connections this thread opens, so a test can hold
    /// the database locked past it without taking 15 seconds per attempt.
    pub(crate) static TEST_BUSY_TIMEOUT: std::cell::Cell<Option<Duration>> =
        const { std::cell::Cell::new(None) };
}

fn busy_timeout() -> Duration {
    #[cfg(test)]
    if let Some(timeout) = TEST_BUSY_TIMEOUT.get() {
        return timeout;
    }
    SQLITE_BUSY_TIMEOUT
}

pub(crate) fn configure_workspace_db(conn: &Connection) -> Result<()> {
    conn.busy_timeout(busy_timeout())?;
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    Ok(())
}

/// Begin a transaction that will write.
///
/// `Connection::transaction` is `BEGIN DEFERRED`: the write lock is only taken
/// at the first write statement. A transaction that reads first - to allocate a
/// sequence, or to merge an existing row - pins a read snapshot, and if another
/// connection commits in between, the upgrade fails with `SQLITE_BUSY`
/// immediately. SQLite cannot invoke the busy handler there, because retrying
/// would silently change what the earlier reads saw, so `busy_timeout` does not
/// apply and the caller sees "database is locked" under ordinary contention.
///
/// `BEGIN IMMEDIATE` takes the write lock up front, where the busy handler does
/// apply and waits.
pub(crate) fn begin_write_transaction(conn: &mut Connection) -> Result<Transaction<'_>> {
    Ok(conn.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

/// Schemas this process has already brought up to date, keyed by database file.
///
/// Migrating is idempotent but not free: [`migrate_workspace_db`] is some
/// ninety `CREATE ... IF NOT EXISTS` statements plus a `PRAGMA table_info`
/// probe per column it might have to add. Every store ran all of it on every
/// connection, and the stores open a connection per operation — including
/// `ProviderEventStore::upsert_event`, once per streamed provider event — so an
/// agent mid-turn re-ran the batch thousands of times.
///
/// This is a CPU and round-trip saving, not a lock one: on an up-to-date
/// database the statements find their work already done and take no write
/// lock. What did take it on every open was the timeline-seq backfill, which
/// now asks with a read first — see
/// `WorkspaceStore::backfill_chat_message_timeline_seq`.
///
/// Keyed per schema as well as per path, because several schemas share one
/// database file.
fn migrated_schemas() -> &'static Mutex<HashSet<(PathBuf, &'static str)>> {
    static MIGRATED: OnceLock<Mutex<HashSet<(PathBuf, &'static str)>>> = OnceLock::new();
    MIGRATED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// The database a connection points at, when it has a stable identity to
/// remember it by. In-memory databases have none — each connection is its own
/// database — so they always migrate.
fn database_key(conn: &Connection) -> Option<PathBuf> {
    match conn.path() {
        Some(path) if !path.is_empty() && path != ":memory:" => Some(PathBuf::from(path)),
        _ => None,
    }
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Run `body` unless this process already migrated `schema` in this database.
///
/// Reports whether `body` ran, so a caller can skip one-off backfills that only
/// make sense beside the DDL.
///
/// `marker_table` is read back before the work is skipped: a database deleted
/// and recreated at a path this process has seen before — which tests do — must
/// be migrated again rather than used empty. That check is a `sqlite_master`
/// read, so the fast path takes no write lock at all.
pub(crate) fn migrate_once(
    conn: &Connection,
    schema: &'static str,
    marker_table: &str,
    body: impl FnOnce(&Connection) -> Result<()>,
) -> Result<bool> {
    let key = database_key(conn);
    if let Some(key) = key.as_ref() {
        let known = migrated_schemas()
            .lock()
            .map(|seen| seen.contains(&(key.clone(), schema)))
            .unwrap_or(false);
        if known && table_exists(conn, marker_table)? {
            return Ok(false);
        }
    }
    body(conn)?;
    if let Some(key) = key {
        if let Ok(mut seen) = migrated_schemas().lock() {
            seen.insert((key, schema));
        }
    }
    Ok(true)
}

/// Bring the workspace database's schema up to date, at most once per process
/// per database. Reports whether the migration actually ran.
pub(crate) fn migrate_workspace_db(conn: &Connection) -> Result<bool> {
    configure_workspace_db(conn)?;
    let migrated = migrate_once(conn, "workspace", "workspaces", migrate_workspace_schema)?;
    // Outside the guard on purpose: this one is owed by databases that already
    // have the schema, so skipping it with the DDL would leave the gap it
    // exists to close. It reads first and writes only when it finds work, so a
    // normal open still takes no write lock.
    let _ = backfill_workspace_name_discoveries(conn);
    Ok(migrated)
}

fn migrate_workspace_schema(conn: &Connection) -> Result<()> {
    // Lets a new file give back free pages in small steps (see `disk_care`).
    // SQLite takes this only before the first page is written; an existing
    // file gets it when it is compacted.
    let pages: i64 = conn.pragma_query_value(None, "page_count", |row| row.get(0))?;
    if pages == 0 {
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    }
    let journal_mode: String = conn.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if journal_mode != "wal" {
        conn.pragma_update(None, "journal_mode", "WAL")?;
    }
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS repositories (
          id INTEGER PRIMARY KEY,
          name TEXT NOT NULL,
          root_path TEXT NOT NULL UNIQUE,
          default_branch TEXT NOT NULL,
          remote_name TEXT NOT NULL DEFAULT 'origin',
          workspace_parent_path TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS workspaces (
          id INTEGER PRIMARY KEY,
          repository_id INTEGER NOT NULL REFERENCES repositories(id),
          name TEXT NOT NULL,
          path TEXT NOT NULL UNIQUE,
          branch TEXT NOT NULL,
          base_ref TEXT NOT NULL,
          port_base INTEGER NOT NULL,
          status TEXT NOT NULL,
          archived_at TEXT,
          agent_metadata_applied_at TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS processes (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          chat_thread_id INTEGER REFERENCES chat_threads(id),
          kind TEXT NOT NULL,
          command TEXT NOT NULL,
          pid INTEGER NOT NULL,
          log_path TEXT NOT NULL,
          status TEXT NOT NULL,
          started_at TEXT NOT NULL,
          ended_at TEXT,
          session_harness_metadata TEXT,
          session_resume_id TEXT,
          pid_start_time INTEGER,
          mark TEXT,
          service_pid INTEGER,
          service_start_time INTEGER,
          service_run TEXT
        );

        CREATE TABLE IF NOT EXISTS pull_requests (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL UNIQUE REFERENCES workspaces(id),
          provider TEXT NOT NULL,
          number INTEGER NOT NULL,
          url TEXT NOT NULL,
          state TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS todos (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          text TEXT NOT NULL,
          status TEXT NOT NULL,
          source TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS review_comments (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          file_path TEXT NOT NULL,
          line_number INTEGER,
          body TEXT NOT NULL,
          status TEXT NOT NULL,
          github_thread_id TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS viewed_files (
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          path TEXT NOT NULL,
          digest TEXT NOT NULL,
          PRIMARY KEY (workspace_id, path)
        );

        CREATE TABLE IF NOT EXISTS checkpoints (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          session_id INTEGER REFERENCES processes(id),
          git_ref TEXT NOT NULL,
          message TEXT NOT NULL,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS spotlight_sessions (
          id INTEGER PRIMARY KEY,
          repository_id INTEGER NOT NULL REFERENCES repositories(id),
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          workspace_name TEXT NOT NULL,
          patch_path TEXT NOT NULL,
          status TEXT NOT NULL,
          started_at TEXT NOT NULL,
          ended_at TEXT
        );

        CREATE TABLE IF NOT EXISTS linked_directories (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          target_workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          created_at TEXT NOT NULL,
          UNIQUE(workspace_id, target_workspace_id)
        );

        CREATE TABLE IF NOT EXISTS chat_threads (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          provider TEXT NOT NULL,
          title TEXT NOT NULL,
          status TEXT NOT NULL,
          native_thread_id TEXT,
          harness_metadata TEXT,
          model TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          archived_at TEXT
        );

        CREATE TABLE IF NOT EXISTS chat_messages (
          id INTEGER PRIMARY KEY,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id),
          role TEXT NOT NULL,
          content TEXT NOT NULL,
          source TEXT NOT NULL,
          timeline_seq INTEGER,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS chat_queued_inputs (
          id INTEGER PRIMARY KEY,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          input TEXT NOT NULL,
          visible_input TEXT,
          input_kind TEXT NOT NULL,
          session_kind TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_chat_queued_inputs_thread
          ON chat_queued_inputs(thread_id, id);

        CREATE TABLE IF NOT EXISTS chat_timeline_seq (
          id INTEGER PRIMARY KEY AUTOINCREMENT
        );

        CREATE TABLE IF NOT EXISTS codex_parse_cursors (
          process_id INTEGER PRIMARY KEY REFERENCES processes(id) ON DELETE CASCADE,
          fingerprint TEXT,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS chat_events (
          id INTEGER PRIMARY KEY,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          process_id INTEGER NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
          kind TEXT NOT NULL,
          title TEXT NOT NULL,
          body TEXT NOT NULL DEFAULT '',
          path TEXT,
          payload_json TEXT NOT NULL,
          timeline_seq INTEGER NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS session_events (
          id INTEGER PRIMARY KEY,
          process_id INTEGER NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
          sequence INTEGER NOT NULL,
          occurred_at_ms INTEGER NOT NULL,
          source TEXT NOT NULL,
          raw_text TEXT,
          payload_json TEXT NOT NULL,
          created_at TEXT NOT NULL,
          UNIQUE(process_id, sequence)
        );

        CREATE TABLE IF NOT EXISTS pty_chunks (
          id INTEGER PRIMARY KEY,
          process_id INTEGER NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
          sequence INTEGER NOT NULL,
          occurred_at_ms INTEGER NOT NULL,
          stream TEXT NOT NULL DEFAULT 'stdout_pty',
          text TEXT NOT NULL,
          created_at TEXT NOT NULL,
          UNIQUE(process_id, sequence)
        );

        CREATE TABLE IF NOT EXISTS provider_events (
          id INTEGER PRIMARY KEY,
          identity_key TEXT NOT NULL UNIQUE,
          provider TEXT NOT NULL,
          provider_event_id TEXT,
          provider_item_id TEXT,
          provider_thread_id TEXT,
          provider_turn_id TEXT,
          parent_provider_item_id TEXT,
          parent_provider_thread_id TEXT,
          workspace_id INTEGER REFERENCES workspaces(id) ON DELETE CASCADE,
          chat_thread_id INTEGER REFERENCES chat_threads(id) ON DELETE CASCADE,
          process_id INTEGER REFERENCES processes(id) ON DELETE CASCADE,
          phase TEXT NOT NULL,
          kind TEXT NOT NULL,
          provider_subtype TEXT,
          provider_sequence INTEGER,
          received_sequence INTEGER NOT NULL,
          timeline_seq INTEGER,
          occurred_at_ms INTEGER NOT NULL,
          normalized_payload_json TEXT NOT NULL,
          raw_json TEXT NOT NULL,
          schema_version INTEGER NOT NULL,
          adapter_version TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_provider_events_thread
          ON provider_events(provider, provider_thread_id, received_sequence, id);

        CREATE INDEX IF NOT EXISTS idx_provider_events_chat_thread
          ON provider_events(chat_thread_id, received_sequence, id);

        CREATE INDEX IF NOT EXISTS idx_provider_events_process
          ON provider_events(process_id, received_sequence, id);

        -- Every event write allocates `MAX(received_sequence) + 1`; this makes
        -- that a single index probe instead of a walk under the write lock.
        CREATE INDEX IF NOT EXISTS idx_provider_events_received_sequence
          ON provider_events(received_sequence);
        -- `MAX(timeline_seq) ... WHERE workspace_id = ?` runs on every summary
        -- refresh, and the Changes tab filters by workspace: both walked the
        -- whole table (~140 ms warm on a real database).
        CREATE INDEX IF NOT EXISTS idx_provider_events_workspace_timeline
          ON provider_events(workspace_id, timeline_seq);
        -- The achievements page counts events by kind, a dozen times, and the
        -- busiest of those also groups by thread. Without this each count
        -- scanned the whole table, payload blobs included: ~0.7 s apiece, ~20 s
        -- for the page, on a 3 GB database. Covering, so a count never reads
        -- a row. Building it on an existing database is a one-time scan.
        CREATE INDEX IF NOT EXISTS idx_provider_events_kind_thread
          ON provider_events(kind, chat_thread_id);

        CREATE TABLE IF NOT EXISTS provider_inputs (
          id TEXT PRIMARY KEY,
          provider TEXT NOT NULL,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          process_id INTEGER NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
          native_session_id TEXT,
          input_kind TEXT NOT NULL,
          delivery TEXT NOT NULL,
          provider_input TEXT NOT NULL,
          visible_input TEXT,
          state TEXT NOT NULL,
          acknowledgement TEXT,
          error TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_provider_inputs_process
          ON provider_inputs(process_id, state, updated_at);

        CREATE INDEX IF NOT EXISTS idx_provider_inputs_thread
          ON provider_inputs(thread_id, state, updated_at);

        CREATE TABLE IF NOT EXISTS provider_interactions (
          id TEXT PRIMARY KEY,
          provider_key TEXT NOT NULL,
          workspace TEXT NOT NULL,
          thread_id INTEGER NOT NULL,
          session_id INTEGER NOT NULL,
          native_session_id TEXT,
          native_id TEXT NOT NULL,
          kind TEXT NOT NULL,
          title TEXT NOT NULL,
          detail TEXT NOT NULL,
          choices_json TEXT NOT NULL,
          native_request_json TEXT NOT NULL,
          request_fingerprint TEXT NOT NULL,
          status TEXT NOT NULL,
          resolution_json TEXT,
          native_response_json TEXT,
          error TEXT,
          created_at TEXT NOT NULL,
          resolved_at TEXT,
          consumed_at TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_provider_interactions_thread
          ON provider_interactions(thread_id, status, created_at);

        CREATE INDEX IF NOT EXISTS idx_provider_interactions_fingerprint
          ON provider_interactions(request_fingerprint, status, created_at);

        CREATE UNIQUE INDEX IF NOT EXISTS idx_provider_interactions_pending_fingerprint
          ON provider_interactions(request_fingerprint)
          WHERE status = 'pending';

        CREATE TABLE IF NOT EXISTS notification_devices (
          id INTEGER PRIMARY KEY,
          platform TEXT NOT NULL,
          token TEXT NOT NULL UNIQUE,
          app_bundle TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_notification_devices_platform
          ON notification_devices(platform, updated_at);

        CREATE TABLE IF NOT EXISTS daemon_identity (
          id INTEGER PRIMARY KEY CHECK (id = 1),
          self_id TEXT NOT NULL,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS provider_event_raw_payloads (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          identity_key TEXT NOT NULL,
          provider TEXT NOT NULL,
          chat_thread_id INTEGER,
          process_id INTEGER,
          phase TEXT NOT NULL,
          kind TEXT NOT NULL,
          provider_sequence INTEGER,
          raw_sequence INTEGER NOT NULL,
          occurred_at_ms INTEGER NOT NULL,
          raw_json TEXT NOT NULL,
          created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_provider_event_raw_payloads_identity
          ON provider_event_raw_payloads(identity_key, raw_sequence, id);

        CREATE INDEX IF NOT EXISTS idx_provider_event_raw_payloads_chat_thread
          ON provider_event_raw_payloads(chat_thread_id, raw_sequence, id);

        CREATE TABLE IF NOT EXISTS workspace_timeline (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL,
          workspace_name TEXT NOT NULL,
          kind TEXT NOT NULL,
          summary TEXT NOT NULL,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS workspace_ui_state (
          workspace_id INTEGER PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
          changes_scope TEXT,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS deleted_workspace_logs (
          log_path TEXT PRIMARY KEY,
          deleted_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS workspace_lifecycle_jobs (
          id INTEGER PRIMARY KEY,
          kind TEXT NOT NULL,
          status TEXT NOT NULL,
          workspace_id INTEGER,
          payload_json TEXT NOT NULL,
          error TEXT,
          attempts INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          started_at TEXT,
          finished_at TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_workspace_lifecycle_jobs_status
          ON workspace_lifecycle_jobs(status, id);

        CREATE TABLE IF NOT EXISTS tasks (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          title TEXT NOT NULL,
          body TEXT NOT NULL DEFAULT '',
          status TEXT NOT NULL,
          owner_session_id INTEGER REFERENCES chat_threads(id),
          owner TEXT,
          intended_areas TEXT NOT NULL DEFAULT '',
          blocked_reason TEXT,
          review_notes TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_tasks_workspace ON tasks(workspace_id, id);

        -- scope_id is 0 for workspace-scoped summaries so the UNIQUE index holds
        -- (SQLite treats NULLs as distinct).
        CREATE TABLE IF NOT EXISTS summaries (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          scope_type TEXT NOT NULL,
          scope_id INTEGER NOT NULL DEFAULT 0,
          body_markdown TEXT NOT NULL,
          source_refs TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          UNIQUE(workspace_id, scope_type, scope_id)
        );

        CREATE TABLE IF NOT EXISTS context_attachments (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          source TEXT NOT NULL,
          kind TEXT NOT NULL,
          body_or_ref TEXT NOT NULL,
          scope TEXT NOT NULL DEFAULT '',
          pinned INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_context_attachments_workspace
          ON context_attachments(workspace_id, id);

        -- Durable per-session diff provenance: what each agent changed, the
        -- stored patch, and the commands/risks/blockers that came with it.
        CREATE TABLE IF NOT EXISTS diff_contributions (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          session_id INTEGER NOT NULL REFERENCES chat_threads(id),
          files TEXT NOT NULL DEFAULT '',
          still_present TEXT NOT NULL DEFAULT '',
          patch_ref TEXT,
          commands TEXT NOT NULL DEFAULT '',
          risks TEXT NOT NULL DEFAULT '',
          blockers TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          UNIQUE(workspace_id, session_id)
        );

        CREATE INDEX IF NOT EXISTS idx_diff_contributions_workspace
          ON diff_contributions(workspace_id, id);

        CREATE TABLE IF NOT EXISTS background_tasks (
          id INTEGER PRIMARY KEY,
          repository_id INTEGER NOT NULL REFERENCES repositories(id),
          repository_name TEXT NOT NULL,
          workspace_id INTEGER REFERENCES workspaces(id),
          workspace_name TEXT,
          task_id INTEGER REFERENCES tasks(id),
          title TEXT NOT NULL,
          prompt TEXT NOT NULL,
          provider TEXT NOT NULL,
          status TEXT NOT NULL,
          run_checks INTEGER NOT NULL DEFAULT 1,
          open_pr INTEGER NOT NULL DEFAULT 0,
          draft_pr INTEGER NOT NULL DEFAULT 1,
          detail TEXT NOT NULL DEFAULT '',
          error TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_background_tasks_status
          ON background_tasks(status, id);

        -- Cursor state for continuously maintained summaries: what evidence the
        -- last auto-refresh saw, so unchanged evidence skips a rewrite.
        CREATE TABLE IF NOT EXISTS summary_refresh_state (
          id INTEGER PRIMARY KEY,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
          scope_type TEXT NOT NULL,
          scope_id INTEGER NOT NULL DEFAULT 0,
          source TEXT NOT NULL DEFAULT 'auto',
          evidence_hash TEXT NOT NULL DEFAULT '',
          latest_message_id INTEGER,
          latest_provider_sequence INTEGER,
          last_refreshed_at TEXT NOT NULL,
          UNIQUE(workspace_id, scope_type, scope_id)
        );

        CREATE INDEX IF NOT EXISTS idx_summary_refresh_state_workspace
          ON summary_refresh_state(workspace_id, scope_type, scope_id);

        -- Which generated workspace names have ever been used on this
        -- machine. Rows outlive the workspace that earned them: a name stays
        -- discovered after its workspace is archived or discarded, which is
        -- the whole point of the achievements discovery list.
        CREATE TABLE IF NOT EXISTS workspace_name_discoveries (
          name TEXT PRIMARY KEY,
          discovered_at TEXT NOT NULL
        );

        -- What deleted rows contributed to the achievement metrics. A
        -- workspace delete removes its sessions, chats and events, so their
        -- counts are added here in the same transaction and the achievements
        -- page reads live rows plus this tally. Starts empty: rows deleted
        -- before this table existed cannot be recovered.
        CREATE TABLE IF NOT EXISTS achievement_retired_totals (
          metric TEXT PRIMARY KEY,
          value INTEGER NOT NULL
        );

        -- The same for metrics that count distinct values (models,
        -- providers): the values deleted rows had seen.
        CREATE TABLE IF NOT EXISTS achievement_retired_values (
          metric TEXT NOT NULL,
          value TEXT NOT NULL,
          PRIMARY KEY (metric, value)
        );

        -- Why a chat's turn was refused by its provider (see turn_stop.rs).
        -- At most one row per chat has no cleared_at: the chat's current stop.
        CREATE TABLE IF NOT EXISTS turn_stops (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          provider TEXT NOT NULL,
          cause TEXT NOT NULL,
          limit_window TEXT,
          resets_at INTEGER,
          shapes_json TEXT NOT NULL DEFAULT '[]',
          stopped_at INTEGER NOT NULL,
          cleared_at INTEGER
        );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_turn_stops_current
          ON turn_stops(thread_id) WHERE cleared_at IS NULL;

        -- Branches on their way to being merged (see ship/run.rs), with what
        -- each has tried. One at a time per workspace.
        CREATE TABLE IF NOT EXISTS ship_runs (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          workspace_id INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          state TEXT NOT NULL,
          step_json TEXT,
          note TEXT NOT NULL,
          head TEXT,
          head_since INTEGER,
          base TEXT,
          started_by TEXT NOT NULL,
          tried_json TEXT NOT NULL DEFAULT '{}',
          -- The pull request the person lets go on without the review bot.
          without_bot INTEGER,
          started_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_ship_runs_working
          ON ship_runs(workspace_id) WHERE state = 'working';

        -- Prompts that run at set times (see schedules.rs). A target that is
        -- gone leaves a schedule that pauses itself and says why.
        CREATE TABLE IF NOT EXISTS schedules (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          name TEXT NOT NULL,
          prompt TEXT NOT NULL,
          when_json TEXT NOT NULL,
          kind TEXT NOT NULL,
          repository_id INTEGER REFERENCES repositories(id) ON DELETE SET NULL,
          provider TEXT,
          model TEXT,
          draft_pr INTEGER NOT NULL DEFAULT 0,
          thread_id INTEGER REFERENCES chat_threads(id) ON DELETE SET NULL,
          paused INTEGER NOT NULL DEFAULT 0,
          paused_because TEXT,
          next_at INTEGER,
          -- In a row, since the last run that worked.
          failures INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS schedule_runs (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          schedule_id INTEGER NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
          due_at INTEGER NOT NULL,
          by_hand INTEGER NOT NULL DEFAULT 0,
          state TEXT NOT NULL,
          held INTEGER NOT NULL DEFAULT 0,
          -- The agent has its message. A run that ends before this is lost.
          sent INTEGER NOT NULL DEFAULT 0,
          note TEXT NOT NULL,
          started_at INTEGER,
          ended_at INTEGER,
          idle_since INTEGER,
          worked INTEGER NOT NULL DEFAULT 0,
          looked_at INTEGER,
          workspace_id INTEGER REFERENCES workspaces(id) ON DELETE SET NULL,
          thread_id INTEGER REFERENCES chat_threads(id) ON DELETE SET NULL,
          result TEXT
        );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_schedule_runs_due
          ON schedule_runs(schedule_id, due_at) WHERE by_hand = 0;
        CREATE UNIQUE INDEX IF NOT EXISTS idx_schedule_runs_open
          ON schedule_runs(schedule_id) WHERE state IN ('waiting', 'working');

        -- One row while everything is paused.
        CREATE TABLE IF NOT EXISTS schedule_pause (
          id INTEGER PRIMARY KEY CHECK (id = 1),
          since INTEGER NOT NULL
        );

        -- What each turn used (see usage_records.rs): numbers and names only.
        -- The names are copies, because the rows outlive chat and workspace.
        CREATE TABLE IF NOT EXISTS usage_records (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          recorded_at INTEGER NOT NULL,
          thread_id INTEGER REFERENCES chat_threads(id) ON DELETE SET NULL,
          workspace_id INTEGER REFERENCES workspaces(id) ON DELETE SET NULL,
          workspace TEXT NOT NULL,
          repository TEXT NOT NULL,
          agent TEXT NOT NULL,
          model TEXT,
          input_tokens INTEGER NOT NULL,
          cache_read_tokens INTEGER NOT NULL,
          cache_write_tokens INTEGER,
          output_tokens INTEGER NOT NULL,
          thinking_tokens INTEGER,
          cost_usd REAL
        );

        CREATE INDEX IF NOT EXISTS idx_usage_records_time ON usage_records(recorded_at);
        CREATE INDEX IF NOT EXISTS idx_usage_records_thread ON usage_records(thread_id);
        CREATE INDEX IF NOT EXISTS idx_usage_records_workspace ON usage_records(workspace_id);

        -- The last running totals an agent reported for a conversation.
        CREATE TABLE IF NOT EXISTS usage_totals (
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          conversation TEXT NOT NULL,
          counter TEXT NOT NULL,
          input_tokens INTEGER NOT NULL,
          cache_read_tokens INTEGER NOT NULL,
          cache_write_tokens INTEGER,
          output_tokens INTEGER NOT NULL,
          thinking_tokens INTEGER,
          cost_usd REAL,
          PRIMARY KEY (thread_id, conversation, counter)
        );

        -- How full a chat's context was when its agent last said (chat_usage.rs).
        CREATE TABLE IF NOT EXISTS chat_context (
          thread_id INTEGER PRIMARY KEY REFERENCES chat_threads(id) ON DELETE CASCADE,
          used_tokens INTEGER,
          window_tokens INTEGER,
          model TEXT,
          measured_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS layout_presets (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          layout_json TEXT NOT NULL,
          hidden_json TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );
        ",
    )?;
    conn.execute_batch(crate::projection_index::SCHEMA)?;
    // Discovery is a toy; it does not get to fail opening the database. A miss
    // here is retried on the next open.
    remove_chat_events_exact_unique_constraint(conn)?;
    // How long a scheduled run has been at work, in seconds, when that was last
    // added to, and when its chat had taken its message.
    ensure_column(
        conn,
        "schedule_runs",
        "worked",
        "ALTER TABLE schedule_runs ADD COLUMN worked INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        conn,
        "schedule_runs",
        "looked_at",
        "ALTER TABLE schedule_runs ADD COLUMN looked_at INTEGER",
    )?;
    // When the messages waiting behind a usage limit were let go, and when the
    // person stopped the chat, which means they are not let go by themselves.
    ensure_column(
        conn,
        "turn_stops",
        "released_at",
        "ALTER TABLE turn_stops ADD COLUMN released_at INTEGER",
    )?;
    ensure_column(
        conn,
        "review_comments",
        "end_line",
        "ALTER TABLE review_comments ADD COLUMN end_line INTEGER",
    )?;
    // Written over a connection with less than full access. Agents are
    // never handed those.
    ensure_column(
        conn,
        "review_comments",
        "from_guest",
        "ALTER TABLE review_comments ADD COLUMN from_guest INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        conn,
        "turn_stops",
        "parked_at",
        "ALTER TABLE turn_stops ADD COLUMN parked_at INTEGER",
    )?;
    // Set while a person edits a queued message, which keeps it in the queue.
    ensure_column(
        conn,
        "chat_queued_inputs",
        "editing_until",
        "ALTER TABLE chat_queued_inputs ADD COLUMN editing_until INTEGER",
    )?;
    // When the person last resumed the turn that was cut off.
    ensure_column(
        conn,
        "turn_stops",
        "resumed_at",
        "ALTER TABLE turn_stops ADD COLUMN resumed_at INTEGER",
    )?;
    // The message this stop refused, while it is not certain that the turn is
    // over; see `put_back_refused_messages`.
    ensure_column(
        conn,
        "turn_stops",
        "refused_input_id",
        "ALTER TABLE turn_stops ADD COLUMN refused_input_id TEXT",
    )?;
    ensure_column(
        conn,
        "processes",
        "exit_code",
        "ALTER TABLE processes ADD COLUMN exit_code INTEGER",
    )?;
    // Which access token registered a push device, so revoking the token
    // also silences the devices it enrolled. NULL for the local socket and
    // the legacy shared token.
    ensure_column(
        conn,
        "notification_devices",
        "registered_by",
        "ALTER TABLE notification_devices ADD COLUMN registered_by TEXT",
    )?;
    ensure_column(
        conn,
        "processes",
        "session_harness_metadata",
        "ALTER TABLE processes ADD COLUMN session_harness_metadata TEXT",
    )?;
    ensure_column(
        conn,
        "processes",
        "session_resume_id",
        "ALTER TABLE processes ADD COLUMN session_resume_id TEXT",
    )?;
    ensure_column(
        conn,
        "processes",
        "chat_thread_id",
        "ALTER TABLE processes ADD COLUMN chat_thread_id INTEGER REFERENCES chat_threads(id)",
    )?;
    ensure_column(
        conn,
        "processes",
        "pid_start_time",
        "ALTER TABLE processes ADD COLUMN pid_start_time INTEGER",
    )?;
    // By what an agent that outlived its service is known again; see
    // `leftover`.
    ensure_column(
        conn,
        "processes",
        "mark",
        "ALTER TABLE processes ADD COLUMN mark TEXT",
    )?;
    ensure_column(
        conn,
        "processes",
        "service_pid",
        "ALTER TABLE processes ADD COLUMN service_pid INTEGER",
    )?;
    ensure_column(
        conn,
        "processes",
        "service_start_time",
        "ALTER TABLE processes ADD COLUMN service_start_time INTEGER",
    )?;
    ensure_column(
        conn,
        "processes",
        "service_run",
        "ALTER TABLE processes ADD COLUMN service_run TEXT",
    )?;
    ensure_column(
        conn,
        "chat_messages",
        "timeline_seq",
        "ALTER TABLE chat_messages ADD COLUMN timeline_seq INTEGER",
    )?;
    // Partial, over the un-numbered rows alone: every store open asks whether
    // the timeline-seq backfill is owed, and this makes that question a lookup
    // in an index that is empty on a database where it is not.
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_chat_messages_timeline_seq_missing
           ON chat_messages(id) WHERE timeline_seq IS NULL",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "agent_metadata_applied_at",
        "ALTER TABLE workspaces ADD COLUMN agent_metadata_applied_at TEXT",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_changed_files",
        "ALTER TABLE workspaces ADD COLUMN git_changed_files INTEGER",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_diff_additions",
        "ALTER TABLE workspaces ADD COLUMN git_diff_additions INTEGER",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_diff_deletions",
        "ALTER TABLE workspaces ADD COLUMN git_diff_deletions INTEGER",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_branch_ahead",
        "ALTER TABLE workspaces ADD COLUMN git_branch_ahead INTEGER",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_branch_behind",
        "ALTER TABLE workspaces ADD COLUMN git_branch_behind INTEGER",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_has_upstream",
        "ALTER TABLE workspaces ADD COLUMN git_has_upstream INTEGER",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "git_facts_computed_at_ms",
        "ALTER TABLE workspaces ADD COLUMN git_facts_computed_at_ms INTEGER",
    )?;
    ensure_column(
        conn,
        "provider_events",
        "timeline_seq",
        "ALTER TABLE provider_events ADD COLUMN timeline_seq INTEGER",
    )?;
    ensure_column(
        conn,
        "chat_threads",
        "task_id",
        "ALTER TABLE chat_threads ADD COLUMN task_id INTEGER REFERENCES tasks(id)",
    )?;
    ensure_column(
        conn,
        "chat_threads",
        "intended_areas",
        "ALTER TABLE chat_threads ADD COLUMN intended_areas TEXT",
    )?;
    ensure_column(
        conn,
        "context_attachments",
        "pinned",
        "ALTER TABLE context_attachments ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        conn,
        "tasks",
        "owner",
        "ALTER TABLE tasks ADD COLUMN owner TEXT",
    )?;
    ensure_column(
        conn,
        "pull_requests",
        "checks_state",
        "ALTER TABLE pull_requests ADD COLUMN checks_state TEXT",
    )?;
    ensure_column(
        conn,
        "pull_requests",
        "checks_counts_json",
        "ALTER TABLE pull_requests ADD COLUMN checks_counts_json TEXT",
    )?;
    // Which process is running a lifecycle job right now. The CLI and the
    // daemon both recover jobs on open; this is what stops them running the
    // same one twice.
    ensure_column(
        conn,
        "workspace_lifecycle_jobs",
        "claimed_by",
        "ALTER TABLE workspace_lifecycle_jobs ADD COLUMN claimed_by TEXT",
    )?;
    // Who asked for a workspace, so that asking again gives the same one, and
    // the chat it was started with.
    ensure_column(
        conn,
        "workspace_lifecycle_jobs",
        "request_id",
        "ALTER TABLE workspace_lifecycle_jobs ADD COLUMN request_id TEXT",
    )?;
    ensure_column(
        conn,
        "workspace_lifecycle_jobs",
        "thread_id",
        "ALTER TABLE workspace_lifecycle_jobs ADD COLUMN thread_id INTEGER",
    )?;
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_workspace_lifecycle_jobs_request
           ON workspace_lifecycle_jobs(request_id) WHERE request_id IS NOT NULL;",
    )?;
    // Providers ask in batches of questions with labelled options; the original
    // flat `choices_json` cannot hold that shape.
    ensure_column(
        conn,
        "provider_interactions",
        "questions_json",
        "ALTER TABLE provider_interactions ADD COLUMN questions_json TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_column(
        conn,
        "provider_interactions",
        "auto_resolution_ms",
        "ALTER TABLE provider_interactions ADD COLUMN auto_resolution_ms INTEGER",
    )?;
    // Where the plan behind a PlanApproval was written in the workspace.
    ensure_column(
        conn,
        "provider_interactions",
        "plan_path",
        "ALTER TABLE provider_interactions ADD COLUMN plan_path TEXT",
    )?;
    ensure_column(
        conn,
        "chat_threads",
        "plan_mode",
        "ALTER TABLE chat_threads ADD COLUMN plan_mode INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        conn,
        "chat_threads",
        "plan_path",
        "ALTER TABLE chat_threads ADD COLUMN plan_path TEXT",
    )?;
    ensure_column(
        conn,
        "chat_threads",
        "approval_mode",
        "ALTER TABLE chat_threads ADD COLUMN approval_mode TEXT",
    )?;
    ensure_column(
        conn,
        "chat_threads",
        "model",
        "ALTER TABLE chat_threads ADD COLUMN model TEXT",
    )?;
    ensure_column(
        conn,
        "tasks",
        "review_notes",
        "ALTER TABLE tasks ADD COLUMN review_notes TEXT NOT NULL DEFAULT ''",
    )?;
    // Archductors. The hidden home repository and workspace their chats live
    // in are told apart by `kind`; every listing filters on it. The tables
    // reference `chat_threads` and `workspaces`, so they come after both.
    ensure_column(
        conn,
        "repositories",
        "kind",
        "ALTER TABLE repositories ADD COLUMN kind TEXT NOT NULL DEFAULT 'git'",
    )?;
    ensure_column(
        conn,
        "workspaces",
        "kind",
        "ALTER TABLE workspaces ADD COLUMN kind TEXT NOT NULL DEFAULT 'worktree'",
    )?;
    conn.execute_batch(crate::archductors::SCHEMA)?;
    conn.execute_batch(crate::archductor_actions::SCHEMA)?;
    conn.execute_batch(crate::archductor_decisions::SCHEMA)?;
    // Set when the hidden naming request has been attached to a message for this
    // chat. Asking is a one-shot; inferring it from queue/message state races the
    // in-flight first message.
    ensure_column(
        conn,
        "chat_threads",
        "naming_requested_at",
        "ALTER TABLE chat_threads ADD COLUMN naming_requested_at TEXT",
    )?;
    // How many times we have asked this chat for names without getting them
    // back. A model can ignore the block, so the ask retries against this cap
    // and then falls back to a name derived from the request itself.
    ensure_column(
        conn,
        "chat_threads",
        "naming_attempts",
        "ALTER TABLE chat_threads ADD COLUMN naming_attempts INTEGER NOT NULL DEFAULT 0",
    )?;
    // Metadata cursor at the moment the last naming ask went out. A retry may
    // only go out once the agent has answered something, otherwise a fast
    // follow-up message would ask again while the first ask is still in flight.
    ensure_column(
        conn,
        "chat_threads",
        "naming_requested_seq",
        "ALTER TABLE chat_threads ADD COLUMN naming_requested_seq INTEGER NOT NULL DEFAULT -1",
    )?;
    // Whether the current chat title is Archductor's own fallback (the opening
    // words of the request) rather than a name the agent chose. Without it a
    // fallback title is indistinguishable from a real one, so the naming ask
    // stops after the first send and the chat keeps the derived name forever.
    ensure_column(
        conn,
        "chat_threads",
        "title_is_derived",
        "ALTER TABLE chat_threads ADD COLUMN title_is_derived INTEGER NOT NULL DEFAULT 0",
    )?;
    // Highest provider timeline sequence whose assistant text has already been
    // scanned for an Archductor metadata block. Without it every turn boundary
    // would re-apply the whole transcript's directives.
    ensure_column(
        conn,
        "chat_threads",
        "metadata_cursor_seq",
        "ALTER TABLE chat_threads ADD COLUMN metadata_cursor_seq INTEGER NOT NULL DEFAULT 0",
    )?;
    // User turns in this workspace since an agent last wrote the workspace
    // summary. Drives how often the hidden block asks for a summary update, so
    // the ask is periodic rather than every-turn noise. New rows start at the
    // interval so a workspace's very first message carries the ask.
    ensure_column(
        conn,
        "workspaces",
        "summary_turns_since_write",
        "ALTER TABLE workspaces ADD COLUMN summary_turns_since_write INTEGER NOT NULL DEFAULT 3",
    )?;
    // The same pacing for each chat's own note. Chats keep their own counter
    // because their notes are written independently: one chat revising its note
    // must not hold back the reminder for the workspace or for another chat.
    ensure_column(
        conn,
        "chat_threads",
        "summary_turns_since_write",
        "ALTER TABLE chat_threads ADD COLUMN summary_turns_since_write INTEGER NOT NULL DEFAULT 3",
    )?;
    // Whether the branch was generated from the workspace name rather than
    // chosen by whoever created the workspace. Only a generated branch may be
    // renamed by the naming path. NULL on rows created before this was
    // recorded; those fall back to comparing the branch with the name.
    ensure_column(
        conn,
        "workspaces",
        "branch_generated",
        "ALTER TABLE workspaces ADD COLUMN branch_generated INTEGER",
    )?;
    Ok(())
}

fn remove_chat_events_exact_unique_constraint(conn: &Connection) -> Result<()> {
    let create_sql = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'chat_events'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_default();
    if !create_sql.contains("UNIQUE(thread_id, process_id, kind, title, body, payload_json)") {
        return Ok(());
    }

    conn.execute_batch(
        "
        ALTER TABLE chat_events RENAME TO chat_events_with_exact_unique;
        CREATE TABLE chat_events (
          id INTEGER PRIMARY KEY,
          thread_id INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
          process_id INTEGER NOT NULL REFERENCES processes(id) ON DELETE CASCADE,
          kind TEXT NOT NULL,
          title TEXT NOT NULL,
          body TEXT NOT NULL DEFAULT '',
          path TEXT,
          payload_json TEXT NOT NULL,
          timeline_seq INTEGER NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );
        INSERT INTO chat_events (
          id, thread_id, process_id, kind, title, body, path, payload_json, timeline_seq, created_at, updated_at
        )
        SELECT id, thread_id, process_id, kind, title, body, path, payload_json, timeline_seq, created_at, updated_at
        FROM chat_events_with_exact_unique;
        DROP TABLE chat_events_with_exact_unique;
        ",
    )?;
    Ok(())
}

/// Record the pool names of workspaces that predate the discoveries table, so
/// a name stays discovered once its workspace row is deleted.
///
/// Runs on every open rather than when the table is created: databases already
/// on v0.14.0 have the table and still have the gap. Reads first so that the
/// usual open, with nothing to record, never takes the write lock.
fn backfill_workspace_name_discoveries(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare(
        "SELECT name, MIN(created_at) FROM workspaces
         WHERE name NOT IN (SELECT name FROM workspace_name_discoveries)
         GROUP BY name",
    )?;
    let missing = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (name, created_at) in missing {
        if crate::workspace::workspace_name_pool().contains(&name.as_str()) {
            conn.execute(
                "INSERT OR IGNORE INTO workspace_name_discoveries (name, discovered_at)
                 VALUES (?1, ?2)",
                rusqlite::params![name, created_at],
            )?;
        }
    }
    Ok(())
}

pub(crate) fn ensure_column(
    conn: &Connection,
    table: &str,
    column: &str,
    alter_sql: &str,
) -> Result<()> {
    let exists = || -> Result<bool> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names.iter().any(|name| name == column))
    };
    if exists()? {
        return Ok(());
    }
    match conn.execute(alter_sql, []) {
        // Another program may have added it since we looked.
        Err(err) if !exists()? => Err(err.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use rusqlite::Connection;

    use super::{configure_workspace_db, ensure_column, migrate_workspace_db, table_exists};
    use crate::workspace::WorkspaceStore;

    /// The service and a command may both bring a database up to date.
    #[test]
    fn two_programs_can_add_the_same_column_at_once() {
        let temp = tempfile::tempdir().unwrap();
        for round in 0..20 {
            let db_path = temp.path().join(format!("{round}.db"));
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch("CREATE TABLE things (id INTEGER)")
                .unwrap();
            let ready = std::sync::Barrier::new(4);
            thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        let conn = Connection::open(&db_path).unwrap();
                        configure_workspace_db(&conn).unwrap();
                        ready.wait();
                        let add = "ALTER TABLE things ADD COLUMN kind TEXT";
                        ensure_column(&conn, "things", "kind", add).unwrap();
                    });
                }
            });
            let wrong = "ALTER TABLE things ADD COLUMN";
            assert!(ensure_column(&conn, "things", "other", wrong).is_err());
        }
    }

    #[test]
    fn workspace_store_waits_out_a_brief_concurrent_writer() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.db");
        WorkspaceStore::open(&db_path).unwrap();

        let blocker = Connection::open(&db_path).unwrap();
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();

        let open_path = db_path.clone();
        let opening = thread::spawn(move || WorkspaceStore::open(open_path));
        thread::sleep(Duration::from_millis(100));
        blocker.execute_batch("COMMIT").unwrap();

        opening
            .join()
            .unwrap()
            .expect("a short writer lock should not fail an Archductor request");
    }

    /// The cost this guard exists to remove.
    ///
    /// Every store opens a connection per operation, so repeating schema probes
    /// adds overhead. A second open of the same database must skip the DDL.
    #[test]
    fn a_second_open_of_one_database_does_not_migrate_again() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.db");

        let first = Connection::open(&db_path).unwrap();
        assert!(
            migrate_workspace_db(&first).unwrap(),
            "the first open has to build the schema"
        );

        let second = Connection::open(&db_path).unwrap();
        assert!(
            !migrate_workspace_db(&second).unwrap(),
            "a later connection to a migrated database must skip the DDL"
        );
    }

    /// The property every request depends on, through the real door.
    ///
    /// `WorkspaceStore::open` runs on every request, and it used to open a
    /// write transaction on each one for a backfill of rows nobody has written
    /// in months — so a read waited out whatever agent was streaming. With the
    /// probe in front of it, opening a store on an up-to-date database takes no
    /// write lock at all. Removing that probe fails this in 23 seconds with
    /// "database is locked", which is what the daemon was doing to itself.
    #[test]
    fn opening_a_store_on_a_migrated_database_does_not_wait_for_a_writer() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.db");
        let logs = temp.path().join("logs");
        WorkspaceStore::open_with_logs(&db_path, &logs).unwrap();

        let blocker = Connection::open(&db_path).unwrap();
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();

        let started = std::time::Instant::now();
        let opened = WorkspaceStore::open_with_logs(&db_path, &logs);
        let elapsed = started.elapsed();
        blocker.execute_batch("COMMIT").unwrap();

        opened.expect("opening an up-to-date database must not need the write lock");
        assert!(
            elapsed < Duration::from_secs(1),
            "opening a store waited {elapsed:?} on a writer"
        );
    }

    /// Memoized by path, so a database replaced at a path this process has
    /// already seen — which tests do constantly — must be built again rather
    /// than used empty.
    #[test]
    fn a_database_recreated_at_a_known_path_migrates_again() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.db");
        let first = Connection::open(&db_path).unwrap();
        migrate_workspace_db(&first).unwrap();
        drop(first);

        std::fs::remove_file(&db_path).unwrap();
        let fresh = Connection::open(&db_path).unwrap();
        assert!(
            migrate_workspace_db(&fresh).unwrap(),
            "a new database at a seen path still needs its schema"
        );
        assert!(table_exists(&fresh, "workspaces").unwrap());
    }

    #[test]
    fn workspace_database_uses_wal_for_concurrent_reads() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.db");
        WorkspaceStore::open(&db_path).unwrap();
        let conn = Connection::open(db_path).unwrap();

        let mode: String = conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }
}
