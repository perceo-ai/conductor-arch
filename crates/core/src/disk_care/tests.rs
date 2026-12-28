use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

use rusqlite::{params, Connection};

use super::*;

const DAY: u64 = 24 * 60 * 60;

struct Install {
    care: Arc<DiskCare>,
    conn: Connection,
    now: u64,
    temp: tempfile::TempDir,
}

impl Install {
    /// An install in use for 100 days, with one workspace (id 1, "berlin")
    /// that was archived 60 days ago.
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let paths = AppPaths {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            cache_dir: root.join("cache"),
            database_path: root.join("data/archductor.db"),
            logs_dir: root.join("state/logs"),
        };
        fs::create_dir_all(&paths.data_dir).unwrap();
        fs::create_dir_all(&paths.logs_dir).unwrap();
        let conn = Connection::open(&paths.database_path).unwrap();
        crate::storage::migrate_workspace_db(&conn).unwrap();
        // Only the rows under test are filled in, not all they hang on.
        conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        let now = now_epoch_seconds();
        conn.execute(
            "INSERT INTO repositories (id, name, root_path, default_branch, workspace_parent_path, created_at, updated_at)
             VALUES (1, 'demo', '/demo', 'main', '/w', ?1, ?1)",
            [(now - 100 * DAY).to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, repository_id, name, path, branch, base_ref, port_base,
                                     status, archived_at, created_at, updated_at)
             VALUES (1, 1, 'berlin', '/w/berlin', 'berlin', 'main', 1, 'archived', ?1, ?2, ?2)",
            [(now - 60 * DAY).to_string(), (now - 100 * DAY).to_string()],
        )
        .unwrap();
        Self {
            care: Arc::new(DiskCare::new(paths)),
            conn,
            now,
            temp,
        }
    }

    /// Delete the workspace the way the service does, `days` ago.
    fn delete_the_workspace(&self, days: u64) {
        let store = crate::workspace::WorkspaceStore::open_with_logs(
            &self.care.paths.database_path,
            &self.care.paths.logs_dir,
        )
        .unwrap();
        store.delete_workspace_rows(1).unwrap();
        self.conn
            .execute(
                "UPDATE deleted_workspace_logs SET deleted_at = ?1",
                [self.ago(days)],
            )
            .unwrap();
    }

    /// A new workspace with the id and the name of the first one, and a chat
    /// with the number its chat had.
    fn make_the_workspace_again(&self) {
        self.conn
            .execute(
                "INSERT INTO workspaces (id, repository_id, name, path, branch, base_ref,
                                         port_base, status, created_at, updated_at)
                 VALUES (1, 1, 'berlin', '/w/berlin', 'berlin', 'main', 1, 'active', ?1, ?1)",
                [self.ago(3)],
            )
            .unwrap();
        self.chat(3);
    }

    /// Chat number 1 of the workspace, made `days` ago.
    fn chat(&self, days: u64) {
        self.conn
            .execute(
                "INSERT INTO chat_threads
                    (id, workspace_id, provider, title, status, created_at, updated_at)
                 VALUES (1, 1, 'claude', 'c', 'active', ?1, ?1)",
                [self.ago(days)],
            )
            .unwrap();
    }

    fn restore_the_workspace(&self) {
        self.conn
            .execute(
                "UPDATE workspaces SET status = 'active', archived_at = NULL",
                [],
            )
            .unwrap();
    }

    /// Every row of every table a pass has no business with, and every file
    /// but logs.
    fn everything_else(&self) -> Vec<String> {
        let mut names = self
            .conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table'
                 AND name NOT IN ('provider_interactions', 'provider_event_raw_payloads')
                 ORDER BY name",
            )
            .unwrap();
        let tables: Vec<String> = names
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut found = Vec::new();
        for table in tables {
            let mut rows = self
                .conn
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .unwrap();
            let columns = rows.column_count();
            let mut rows = rows.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                let values: Vec<rusqlite::types::Value> =
                    (0..columns).map(|at| row.get(at).unwrap()).collect();
                found.push(format!("{table} {values:?}"));
            }
        }
        let root = self.temp.path();
        for entry in walkdir::WalkDir::new(root).sort_by_file_name() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path.file_name().unwrap().to_string_lossy();
            if entry.file_type().is_file() && !name.contains(".log") && !name.contains(".db") {
                found.push(format!("{} {:?}", path.display(), fs::read(path).unwrap()));
            }
        }
        found
    }

    /// An old file outside the logs, as a workspace or a chat has them.
    fn file(&self, name: &str) {
        let path = self.temp.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, name).unwrap();
        self.age(&path, 90);
    }

    fn ago(&self, days: u64) -> String {
        (self.now - days * DAY).to_string()
    }

    fn log(&self, name: &str, days: u64) -> PathBuf {
        let path = self.care.paths.logs_dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x".repeat(1_000)).unwrap();
        self.age(&path, days);
        path
    }

    fn age(&self, path: &Path, days: u64) {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(self.now - days * DAY);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    /// A process that ended `days` ago, or still runs, with its log.
    fn process(&self, id: i64, kind: &str, days: Option<u64>) -> PathBuf {
        let path = self.log(&format!("berlin/{kind}-{id}.log"), days.unwrap_or(90));
        self.conn
            .execute(
                "INSERT INTO processes
                    (id, workspace_id, kind, command, pid, log_path, status, started_at, ended_at)
                 VALUES (?1, 1, ?2, 'x', 1, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    kind,
                    path.to_string_lossy(),
                    if days.is_some() { "exited" } else { "running" },
                    self.ago(95),
                    days.map(|days| self.ago(days)),
                ],
            )
            .unwrap();
        path
    }

    fn session_event(&self, process: i64) {
        self.conn
            .execute(
                "INSERT INTO session_events
                    (process_id, sequence, occurred_at_ms, source, payload_json, created_at)
                 VALUES (?1, 1, 1, 'x', '{}', '1')",
                [process],
            )
            .unwrap();
    }

    fn raw_copies(&self, count: usize, days: u64) {
        let body = "y".repeat(2_000);
        self.conn.execute_batch("BEGIN").unwrap();
        for _ in 0..count {
            self.conn
                .execute(
                    "INSERT INTO provider_event_raw_payloads
                        (identity_key, provider, phase, kind, raw_sequence, occurred_at_ms,
                         raw_json, created_at)
                     VALUES ('k', 'claude', 'completed', 'turn', 1, 1, ?1, ?2)",
                    params![body, self.ago(days)],
                )
                .unwrap();
        }
        self.conn.execute_batch("COMMIT").unwrap();
    }

    fn question(&self, id: &str, status: &str, days: u64) {
        self.conn
            .execute(
                "INSERT INTO provider_interactions (
                    id, provider_key, workspace, thread_id, session_id, native_id, kind,
                    title, detail, choices_json, native_request_json, request_fingerprint,
                    status, created_at
                 ) VALUES (?1, 'claude', 'berlin', 1, 1, 'n', 'question', 't', 'd', '[]',
                    '{}', ?1, ?2, ?3)",
                params![id, status, self.ago(days)],
            )
            .unwrap();
    }

    fn count(&self, table: &str) -> i64 {
        self.conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    fn pragma(&self, name: &str) -> i64 {
        Connection::open(&self.care.paths.database_path)
            .unwrap()
            .pragma_query_value(None, name, |row| row.get(0))
            .unwrap()
    }

    /// As a database from before files could shrink in steps.
    fn made_by_an_older_version(&self) {
        self.conn
            .execute_batch("PRAGMA auto_vacuum = NONE; VACUUM;")
            .unwrap();
        assert_eq!(self.pragma("auto_vacuum"), 0);
    }
}

#[test]
fn old_logs_go_and_what_can_still_be_opened_stays() {
    let install = Install::new();
    let old_run = install.process(1, "run", Some(40));
    let newest_run = install.process(2, "run", Some(35));
    let old_terminal = install.process(3, "terminal", Some(40));
    let recent_terminal = install.process(4, "terminal", Some(5));
    let recorded = install.process(5, "session", Some(40));
    install.session_event(5);
    // Its conversation is in no table: the log is all there is.
    let only_in_its_log = install.process(6, "session", Some(40));
    let running = install.process(7, "session", None);
    install.process(8, "session", Some(1));

    install.care.pass(false, &|| false);

    for gone in [&old_run, &old_terminal, &recorded] {
        assert!(!gone.exists(), "{}", gone.display());
    }
    for kept in [&newest_run, &recent_terminal, &only_in_its_log, &running] {
        assert!(kept.exists(), "{}", kept.display());
    }
    let last = install.care.status().last.unwrap();
    assert_eq!(last.problem, None);
    assert!(last.freed_bytes >= 3_000, "{last:?}");
}

#[test]
fn logs_of_a_workspace_deleted_over_a_month_ago_go() {
    let install = Install::new();
    let old = install.process(1, "run", Some(41));
    let newest = install.process(2, "run", Some(40));
    install.delete_the_workspace(35);
    install.care.pass(false, &|| false);
    assert!(!old.exists());
    assert!(!newest.exists());
    // Nothing is remembered about what is gone.
    assert_eq!(install.count("deleted_workspace_logs"), 0);
}

#[test]
fn a_workspace_deleted_lately_keeps_even_its_old_logs() {
    let install = Install::new();
    let log = install.process(1, "run", Some(40));
    install.delete_the_workspace(5);
    install.care.pass(false, &|| false);
    assert!(log.exists());
    assert_eq!(install.count("deleted_workspace_logs"), 1);
}

#[test]
fn a_log_with_no_known_deletion_date_goes_only_when_asked() {
    let install = Install::new();
    let unknown = install.log("paris/session-1.log", 40);
    let lately = install.log("paris/session-2.log", 5);
    let before_this_database = install.log("rome/session-3.log", 200);
    let patch = install.log("paris/spotlight-4.patch", 40);
    let daemon = install.log("archcar.log", 40);
    let retired = install.care.paths.state_dir.join("desktop.log");
    fs::write(&retired, "x").unwrap();
    install.age(&retired, 40);

    install.care.pass(false, &|| false);
    assert!(!retired.exists());
    assert!(unknown.exists());

    install.care.pass(true, &|| false);
    assert!(!unknown.exists());
    for kept in [&lately, &before_this_database, &patch, &daemon] {
        assert!(kept.exists(), "{}", kept.display());
    }
}

#[test]
fn a_new_workspace_with_the_name_and_number_of_a_deleted_one_loses_nothing() {
    let install = Install::new();
    let left = install.process(1, "run", Some(40));
    let taken_over = install.process(2, "run", Some(40));
    install.delete_the_workspace(35);
    install.make_the_workspace_again();
    // The same path as before, and a clock that was wrong when it was written.
    install.process(2, "run", Some(40));
    install.process(3, "run", Some(1));
    install.question("asked-here", "allowed", 2);
    // Left by the chat that had this number before.
    install.question("older-than-the-chat", "allowed", 40);

    install.care.pass(false, &|| false);

    assert!(!left.exists());
    assert!(taken_over.exists());
    assert_eq!(install.count("provider_interactions"), 2);
}

#[test]
fn a_renamed_active_workspace_loses_nothing() {
    let install = Install::new();
    install.chat(90);
    let log = install.process(1, "run", Some(40));
    install.process(2, "run", Some(35));
    install.question("old", "allowed", 40);
    install
        .conn
        .execute(
            "UPDATE workspaces SET name = 'lisbon', status = 'active', archived_at = NULL",
            [],
        )
        .unwrap();
    install.care.pass(false, &|| false);
    assert!(log.exists());
    assert_eq!(install.count("provider_interactions"), 1);
}

#[test]
fn a_log_two_processes_share_stays_while_one_of_them_does() {
    let install = Install::new();
    let shared = install.process(1, "run", Some(40));
    install.process(2, "run", Some(35));
    install
        .conn
        .execute(
            "UPDATE processes SET log_path = (SELECT log_path FROM processes WHERE id = 1)",
            [],
        )
        .unwrap();
    install.care.pass(true, &|| false);
    assert!(shared.exists());
}

#[test]
fn settled_questions_go_after_a_month_and_open_ones_stay() {
    let install = Install::new();
    install.chat(90);
    install.question("old", "allowed", 40);
    install.question("withdrawn", "expired", 40);
    install.question("old-open", "pending", 40);
    install.question("recent", "allowed", 5);

    install.care.pass(false, &|| false);

    assert_eq!(install.count("provider_interactions"), 2);
}

#[test]
fn a_question_whose_chat_is_not_known_goes_only_when_asked() {
    let install = Install::new();
    install.question("old", "allowed", 40);
    install.care.pass(false, &|| false);
    assert_eq!(install.count("provider_interactions"), 1);
    install.care.pass(true, &|| false);
    assert_eq!(install.count("provider_interactions"), 0);
}

#[test]
fn nothing_of_an_active_workspace_goes_by_itself() {
    let install = Install::new();
    install.restore_the_workspace();
    install.chat(90);
    let logs = [
        install.process(1, "run", Some(40)),
        install.process(2, "run", Some(35)),
        install.process(3, "session", Some(40)),
        install.process(4, "session", Some(35)),
        // Known to no process, but in the directory of a workspace there is.
        install.log("berlin/run-99.log", 40),
    ];
    install.session_event(3);
    install.question("old", "allowed", 40);
    install.raw_copies(5, 40);

    install.care.pass(false, &|| false);

    for log in &logs {
        assert!(log.exists(), "{}", log.display());
    }
    assert_eq!(install.count("provider_interactions"), 1);
    assert_eq!(install.count("provider_event_raw_payloads"), 5);
}

#[test]
fn a_workspace_archived_lately_is_left_alone() {
    let install = Install::new();
    install
        .conn
        .execute("UPDATE workspaces SET archived_at = ?1", [install.ago(5)])
        .unwrap();
    install.chat(90);
    let log = install.process(1, "run", Some(40));
    install.process(2, "run", Some(35));
    install.question("old", "allowed", 40);

    install.care.pass(false, &|| false);

    assert!(log.exists());
    assert_eq!(install.count("provider_interactions"), 1);
}

#[test]
fn raw_copies_go_only_when_a_person_asks() {
    let install = Install::new();
    install.raw_copies(2_500, 40);
    install.raw_copies(3, 5);
    install.care.pass(false, &|| false);
    assert_eq!(install.count("provider_event_raw_payloads"), 2_503);
    install.care.pass(true, &|| false);
    assert_eq!(install.count("provider_event_raw_payloads"), 3);
}

#[test]
fn the_plan_names_what_asking_deletes_and_deletes_nothing() {
    let install = Install::new();
    install.restore_the_workspace();
    let old = install.process(1, "run", Some(40));
    let newest = install.process(2, "run", Some(35));
    install.question("old", "allowed", 40);
    install.question("open", "pending", 40);
    install.raw_copies(7, 40);
    install.raw_copies(2, 5);

    let plan = install.care.plan().unwrap();
    let expected = DiskCarePlan {
        older_than_days: 30,
        logs: 1,
        log_bytes: 1_000,
        questions: 1,
        raw_copies: 7,
    };
    assert_eq!(plan, expected);
    assert!(old.exists());
    assert_eq!(install.count("provider_interactions"), 2);
    assert_eq!(install.count("provider_event_raw_payloads"), 9);

    install.care.pass(true, &|| false);
    assert!(!old.exists());
    assert!(newest.exists());
    assert_eq!(install.count("provider_interactions"), 1);
    assert_eq!(install.count("provider_event_raw_payloads"), 2);
    let after = install.care.plan().unwrap();
    assert_eq!((after.logs, after.questions, after.raw_copies), (0, 0, 0));
}

/// Fill an install with old things nobody may lose, run both kinds of pass
/// over it, archived and active, and compare every row and file.
fn survives_every_pass(fill: impl Fn(&Install)) {
    for active in [false, true] {
        for asked in [false, true] {
            let install = Install::new();
            if active {
                install.restore_the_workspace();
            }
            fill(&install);
            let before = install.everything_else();
            install.care.pass(asked, &|| false);
            assert_eq!(install.care.status().last.unwrap().problem, None);
            assert_eq!(
                install.everything_else(),
                before,
                "active: {active}, asked: {asked}"
            );
        }
    }
}

#[test]
fn chat_messages_are_never_touched() {
    survives_every_pass(|install| {
        let at = install.ago(90);
        install
            .conn
            .execute(
                "INSERT INTO chat_messages
                    (id, thread_id, role, content, source, created_at, updated_at)
                 VALUES (1, 1, 'user', 'Keep the retry timer', 'x', ?1, ?1)",
                [&at],
            )
            .unwrap();
        install
            .conn
            .execute(
                "INSERT INTO chat_events
                    (id, thread_id, process_id, kind, title, payload_json, timeline_seq,
                     created_at, updated_at)
                 VALUES (1, 1, 1, 'text', 't', '{}', 1, ?1, ?1)",
                [&at],
            )
            .unwrap();
        install.process(1, "session", Some(40));
        install.process(2, "session", Some(35));
        install.session_event(1);
    });
}

#[test]
fn attachments_are_never_touched() {
    survives_every_pass(|install| {
        install
            .conn
            .execute(
                "INSERT INTO context_attachments
                    (id, workspace_id, source, kind, body_or_ref, created_at)
                 VALUES (1, 1, 'x', 'file', 'spec.pdf', ?1)",
                [install.ago(90)],
            )
            .unwrap();
        install.file("data/attachments/1/picture.png");
        install.file("w/berlin/.context/attachments/spec.pdf");
    });
}

#[test]
fn drafts_and_queued_messages_are_never_touched() {
    survives_every_pass(|install| {
        install
            .conn
            .execute(
                "INSERT INTO chat_queued_inputs
                    (id, thread_id, input, input_kind, session_kind, created_at, updated_at)
                 VALUES (1, 1, 'then the tests', 'prompt', 'claude', ?1, ?1)",
                [install.ago(90)],
            )
            .unwrap();
        install.file("state/drafts.json");
        install.file("config/prefs.json");
    });
}

#[test]
fn unmerged_work_is_never_touched() {
    survives_every_pass(|install| {
        install.file("w/berlin/src/uncommitted.rs");
        install.file("w/berlin/.git/refs/heads/berlin");
        // Kept beside the logs, but it is somebody's change.
        install.file("state/logs/paris/spotlight-4.patch");
    });
}

/// Leave holes in the database file, as deleting a chat does.
fn leave_holes(install: &Install) {
    install.raw_copies(2_000, 5);
    install
        .conn
        .execute("DELETE FROM provider_event_raw_payloads", [])
        .unwrap();
}

#[test]
fn the_newest_raw_copy_stays_because_the_next_is_numbered_after_it() {
    let install = Install::new();
    install.raw_copies(5, 40);
    install.care.pass(true, &|| false);
    assert_eq!(install.count("provider_event_raw_payloads"), 1);
}

#[test]
fn a_new_database_shrinks_by_itself() {
    let install = Install::new();
    leave_holes(&install);
    assert!(install.pragma("freelist_count") > 500);
    install.care.pass(false, &|| false);
    assert_eq!(install.pragma("freelist_count"), 0);
    assert!(install.care.status().last.unwrap().freed_bytes > 3_000_000);
}

#[test]
fn an_older_database_shrinks_only_when_asked_and_by_itself_from_then_on() {
    let install = Install::new();
    install.made_by_an_older_version();
    leave_holes(&install);

    install.care.pass(false, &|| false);
    assert!(install.pragma("freelist_count") > 500);

    install.care.pass(true, &|| false);
    assert_eq!(install.pragma("freelist_count"), 0);
    assert_eq!(install.pragma("auto_vacuum"), 2);
    assert!(install.care.status().last.unwrap().freed_bytes > 3_000_000);

    leave_holes(&install);
    install.care.pass(false, &|| false);
    assert_eq!(install.pragma("freelist_count"), 0);
}

#[test]
fn compacting_waits_for_the_agents() {
    let install = Install::new();
    install.made_by_an_older_version();
    install.raw_copies(500, 40);
    let working = Arc::new(AtomicBool::new(true));

    let (care, busy) = (Arc::clone(&install.care), Arc::clone(&working));
    let pass = std::thread::spawn(move || care.pass(true, &|| busy.load(Ordering::SeqCst)));
    let limit = Instant::now() + Duration::from_secs(20);
    while install.care.status().activity != DiskCareActivity::WaitingForAgents {
        assert!(Instant::now() < limit, "{:?}", install.care.status());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(install.pragma("auto_vacuum"), 0);

    working.store(false, Ordering::SeqCst);
    install.care.changed.notify_all();
    pass.join().unwrap();
    assert_eq!(install.pragma("auto_vacuum"), 2);
    assert_eq!(install.care.status().activity, DiskCareActivity::Idle);
}

#[test]
fn a_rewrite_gives_way_and_leaves_the_database_whole() {
    let install = Install::new();
    install.made_by_an_older_version();
    // Enough that it cannot be done before it is told to stop.
    install.raw_copies(60_000, 1);
    let done = compact::rewrite(&install.care.paths.database_path, &|| true).unwrap();
    assert!(!done);
    assert_eq!(install.pragma("auto_vacuum"), 0);
    assert_eq!(install.count("provider_event_raw_payloads"), 60_000);
}

#[test]
fn asking_starts_a_pass_and_stopping_ends_the_wait() {
    let install = Install::new();
    let later = Instant::now() + Duration::from_secs(600);
    install.care.free_up();
    assert_eq!(install.care.status().activity, DiskCareActivity::Cleaning);
    assert_eq!(install.care.next(later), Some(true));
    assert_eq!(install.care.next(Instant::now()), Some(false));
    install.care.close();
    assert_eq!(install.care.next(later), None);
}
