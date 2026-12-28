use std::sync::Mutex;

use super::*;
use crate::archcar::server::{reconcile_managed_sessions, ArchcarServer};
use crate::paths::AppPaths;
use crate::workspace::SessionKind;

const AGENT: u32 = 4242;
const SERVICE: u32 = 4000;

#[derive(Clone)]
struct Program {
    pid: u32,
    start: Option<i64>,
    /// `None` for an environment that cannot be read.
    mark: Option<&'static str>,
}

/// A made-up process list.
#[derive(Default)]
struct Machine {
    programs: Mutex<Vec<Program>>,
    ended: Mutex<Vec<u32>>,
    booted: Option<i64>,
    stubborn: bool,
    /// Another program gets the id while the agent's children are looked up.
    replaced: bool,
}

impl Machine {
    fn with(programs: &[Program]) -> Self {
        Self {
            programs: Mutex::new(programs.to_vec()),
            ..Self::default()
        }
    }
    fn at(&self, pid: u32) -> Option<Program> {
        let programs = self.programs.lock().unwrap();
        programs.iter().find(|program| program.pid == pid).cloned()
    }
    fn ended(&self) -> Vec<u32> {
        self.ended.lock().unwrap().clone()
    }
}

impl Processes for Machine {
    fn alive(&self, pid: u32) -> bool {
        self.at(pid).is_some()
    }
    fn start(&self, pid: u32) -> Option<i64> {
        self.at(pid)?.start
    }
    fn booted(&self) -> Option<i64> {
        self.booted
    }
    fn carries(&self, pid: u32, name: &str, value: &str) -> Option<bool> {
        assert_eq!(name, MARK);
        self.at(pid)?.mark.map(|mark| mark == value)
    }
    fn end(&self, pid: u32, sure: &dyn Fn() -> bool) -> bool {
        if self.replaced {
            self.programs.lock().unwrap()[0].start = Some(9999);
        }
        if !sure() {
            return false;
        }
        self.ended.lock().unwrap().push(pid);
        if !self.stubborn {
            let mut programs = self.programs.lock().unwrap();
            programs.retain(|program| program.pid != pid);
        }
        !self.stubborn
    }
}

fn agent() -> Program {
    Program {
        pid: AGENT,
        start: Some(77),
        mark: Some("m1"),
    }
}

fn saved() -> Saved {
    Saved {
        pid: AGENT,
        start: Some(77),
        mark: Some("m1".to_owned()),
        service: Some(SavedService {
            pid: SERVICE,
            start: Some(5),
            run: Some("earlier".to_owned()),
        }),
        written_at: Some(1000),
    }
}

#[test]
fn an_agent_is_ended_only_if_id_start_and_mark_match() {
    let machine = Machine::with(&[agent()]);
    assert_eq!(settle(&saved(), &machine), Settled::Gone);
    assert_eq!(machine.ended(), [AGENT]);

    let other = |change: fn(&mut Program)| {
        let mut program = agent();
        change(&mut program);
        program
    };
    // What runs at the id, and whether the agent may still be at work.
    let cases = [
        (
            "another start",
            other(|p| p.start = Some(78)),
            Settled::Gone,
        ),
        ("no start to read", other(|p| p.start = None), Settled::Left),
        (
            "another mark",
            other(|p| p.mark = Some("m2")),
            Settled::Left,
        ),
        ("no mark to read", other(|p| p.mark = None), Settled::Left),
    ];
    for (what, program, expected) in cases {
        let machine = Machine::with(&[program]);
        assert_eq!(settle(&saved(), &machine), expected, "{what}");
        assert!(machine.ended().is_empty(), "{what}");
    }
    assert_eq!(settle(&saved(), &Machine::default()), Settled::Gone);
}

#[test]
fn a_session_saved_without_start_or_mark_is_never_ended() {
    let no_mark = Saved {
        mark: None,
        ..saved()
    };
    let no_start = Saved {
        start: None,
        ..saved()
    };
    for (saved, booted, expected) in [
        (&no_mark, None, Settled::Left),
        (&no_start, None, Settled::Left),
        (&no_start, Some(900), Settled::Left),
        // From before the computer was started, so it is another program.
        (&no_start, Some(1001), Settled::Gone),
    ] {
        let machine = Machine {
            booted,
            ..Machine::with(&[agent()])
        };
        assert_eq!(settle(saved, &machine), expected, "{saved:?} {booted:?}");
        assert!(machine.ended().is_empty(), "{saved:?} {booted:?}");
    }
}

#[test]
fn a_process_may_be_stopped_only_if_its_start_was_saved_and_reads_the_same() {
    for (known, now, expected) in [
        (Some(77), Some(77), Some(true)),
        // Another program has the id: nothing is left to stop.
        (Some(77), Some(78), Some(false)),
        (Some(77), None, None),
        (None, Some(77), None),
        (None, None, None),
    ] {
        let saved = Saved {
            start: known,
            ..saved()
        };
        let machine = Machine::with(&[Program {
            start: now,
            ..agent()
        }]);
        let may = may_be_stopped(&saved, &machine);
        assert_eq!(may.ok(), expected, "{known:?} {now:?}");
    }
}

/// The process is this test itself, which nothing can stop by mistake: a tree
/// that holds the caller is refused, with another error.
#[test]
fn a_session_of_an_older_version_is_not_stopped_or_archived_away() {
    let (_temp, store, _, process) = chat("claude");
    store
        .conn
        .execute(
            "UPDATE processes SET pid = ?1, pid_start_time = NULL, mark = NULL,
                    service_pid = NULL, service_start_time = NULL, service_run = NULL",
            [std::process::id()],
        )
        .unwrap();
    let stopped = store.stop_session_process("berlin", process);
    let archived = store.archive("berlin");
    for refused in [stopped.map(drop), archived.map(drop)] {
        let why = format!("{:#}", refused.unwrap_err());
        assert!(why.contains("may be another program by now"), "{why}");
    }
    let status = store.get_process_record(process).unwrap().status;
    assert_eq!(status, crate::workspace::ProcessStatus::Running);
}

#[test]
fn the_agent_of_a_service_that_runs_is_left_alone() {
    let service = |start| Program {
        pid: SERVICE,
        start,
        mark: None,
    };
    for (start, expected) in [
        (Some(5), Settled::Left),
        (None, Settled::Left),
        // The service's id was given to another program.
        (Some(6), Settled::Gone),
    ] {
        let machine = Machine::with(&[agent(), service(start)]);
        assert_eq!(settle(&saved(), &machine), expected, "{start:?}");
        assert_eq!(machine.ended().is_empty(), expected == Settled::Left);
    }
}

#[test]
fn an_agent_that_does_not_end_or_is_replaced_meanwhile_counts_as_left() {
    let stubborn = Machine {
        stubborn: true,
        ..Machine::with(&[agent()])
    };
    assert_eq!(settle(&saved(), &stubborn), Settled::Left);
    let replaced = Machine {
        replaced: true,
        ..Machine::with(&[agent()])
    };
    assert_eq!(settle(&saved(), &replaced), Settled::Left);
    assert!(replaced.ended().is_empty());
}

fn paths(temp: &tempfile::TempDir) -> AppPaths {
    let root = temp.path();
    AppPaths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
        state_dir: root.join("state"),
        cache_dir: root.join("cache"),
        database_path: root.join("data/archductor.db"),
        logs_dir: root.join("state/logs"),
    }
}

#[test]
fn an_agent_left_alone_across_an_update_in_place_blocks_its_chat() {
    let (_temp, store, thread, process) = chat("claude");
    from_before(&store, process);
    // The same process as this service, with the program it ran before.
    let this = SavedService::this();
    store
        .conn
        .execute(
            "UPDATE processes SET service_pid = ?1, service_start_time = ?2",
            params![this.pid, this.start],
        )
        .unwrap();
    let mut unclear = agent();
    unclear.mark = None;
    let unclear = Machine::with(&[unclear]);
    assert!(store.ensure_no_leftover_agent(thread, &unclear).is_err());
    let ours = Machine::with(&[agent()]);
    store.ensure_no_leftover_agent(thread, &ours).unwrap();
    assert_eq!(ours.ended(), [AGENT]);
}

/// Everything in the tables a start may touch.
fn rows(store: &WorkspaceStore) -> Vec<String> {
    let mut rows = Vec::new();
    for table in [
        "processes",
        "provider_events",
        "provider_inputs",
        "turn_stops",
    ] {
        let mut all = store
            .conn
            .prepare(&format!("SELECT * FROM {table}"))
            .unwrap();
        let columns = all.column_count();
        let mut found = all.query([]).unwrap();
        while let Some(row) = found.next().unwrap() {
            let values: Vec<_> = (0..columns).map(|at| row.get_ref(at).unwrap()).collect();
            rows.push(format!("{table}: {values:?}"));
        }
    }
    rows
}

/// The agent is this test itself, so that it runs. A start that looked after
/// it would leave it alone, but say so in its chat.
#[test]
fn a_second_service_touches_nothing_of_the_one_that_runs() {
    let (temp, store, thread, process) = chat("claude");
    let paths = paths(&temp);
    from_before(&store, process);
    store
        .update_session_process_pid(process, std::process::id())
        .unwrap();
    // A chat in the middle of a turn, and a script that has ended.
    store
        .conn
        .execute_batch(&format!(
            "INSERT INTO provider_inputs (id, provider, thread_id, process_id, input_kind,
                 delivery, provider_input, state, created_at, updated_at)
               VALUES ('one', 'claude', {thread}, {process}, 'user', 'auto', 'Go',
                       'acknowledged', '1', '1');
             INSERT INTO processes (workspace_id, kind, command, pid, log_path, status, started_at)
               VALUES (1, 'run', 'true', 2147483000, '', 'running', '1');"
        ))
        .unwrap();
    let before = rows(&store);
    let running = ArchcarServer::bind(paths.clone()).unwrap();
    assert!(ArchcarServer::start(paths.clone()).is_err());
    assert_eq!(rows(&store), before);

    // Once that one is gone, the next does look after them.
    drop(running);
    // A child another test starts right now may hold the socket for a moment.
    let mut next = ArchcarServer::start(paths.clone());
    for _ in 0..100 {
        if next.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        next = ArchcarServer::start(paths.clone());
    }
    assert!(next.is_ok(), "{:?}", next.err());
    assert_ne!(rows(&store), before);
}

/// Whoever finds the endpoint opens the database as well, so its tables must
/// be there by then. An endpoint that is taken ends a start right at that
/// point.
#[test]
fn the_database_is_ready_before_the_endpoint_can_be_found() {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(&temp);
    let _running = ArchcarServer::bind(paths.clone()).unwrap();
    assert!(!paths.database_path.exists());
    assert!(ArchcarServer::start(paths.clone()).is_err());
    let columns: i64 = rusqlite::Connection::open(&paths.database_path)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('processes') WHERE name = 'service_run'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(columns, 1);
}

/// A chat whose agent runs as `program`, saved with a mark.
fn chat(program: &str) -> (tempfile::TempDir, WorkspaceStore, i64, i64) {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(&temp);
    let store = WorkspaceStore::open_app_with_logs(&paths.database_path, &paths.logs_dir).unwrap();
    store
        .conn
        .execute_batch(&format!(
            "INSERT INTO repositories (id, name, root_path, default_branch,
                                       workspace_parent_path, created_at, updated_at)
               VALUES (1, 'demo', '{0}', 'main', '{0}', '1', '1');
             INSERT INTO workspaces (id, repository_id, name, path, branch, base_ref, port_base,
                                     status, created_at, updated_at)
               VALUES (1, 1, 'berlin', '{0}/berlin', 'b', 'main', 3000, 'active', '1', '1');",
            temp.path().display()
        ))
        .unwrap();
    let thread = store
        .create_chat_thread("berlin", "claude", "Claude", None)
        .unwrap()
        .id;
    let mut launch = SessionLaunch {
        kind: SessionKind::CLAUDE,
        program: program.into(),
        args: Vec::new(),
        cwd: temp.path().to_owned(),
        env: Vec::new(),
        harness_metadata: None,
        session_resume_id: None,
    };
    mark(&mut launch);
    let process = store
        .record_session_process_for_thread("berlin", thread, &launch, AGENT)
        .unwrap()
        .id;
    (temp, store, thread, process)
}

/// As if an earlier service had started it, with the mark and start above.
fn from_before(store: &WorkspaceStore, process: i64) {
    let changed = store
        .conn
        .execute(
            "UPDATE processes SET mark = 'm1', pid_start_time = 77, service_pid = ?2,
                    service_start_time = 5, service_run = 'earlier'
              WHERE id = ?1",
            params![process, SERVICE],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

#[test]
fn a_session_is_saved_with_a_mark_of_its_own_and_its_service() {
    let (_temp, store, _, process) = chat("/opt/my/claude");
    let saved = store.saved_session(process).unwrap();
    assert_eq!(saved.pid, AGENT);
    assert_eq!(saved.mark.map(|mark| mark.len()), Some(32));
    let service = saved.service.unwrap();
    assert_eq!(service, SavedService::this());
    assert_eq!(service.pid, std::process::id());
    assert!(saved.written_at.is_some());
}

#[test]
fn a_chat_gets_no_second_agent_while_one_may_be_at_work() {
    // Under a path of the person's own, as well as the usual one.
    for program in ["/opt/my/claude", "claude"] {
        let (_temp, store, thread, process) = chat(program);
        // One this service started itself is not a leftover.
        let own = Machine::with(&[agent()]);
        store.ensure_no_leftover_agent(thread, &own).unwrap();
        assert!(own.ended().is_empty());

        from_before(&store, process);
        let mut unclear = agent();
        unclear.mark = None;
        let unclear = Machine::with(&[unclear]);
        let refused = store.ensure_no_leftover_agent(thread, &unclear);
        assert!(refused.unwrap_err().to_string().contains("process 4242"));
        assert!(unclear.ended().is_empty());

        let ours = Machine::with(&[agent()]);
        store.ensure_no_leftover_agent(thread, &ours).unwrap();
        assert_eq!(ours.ended(), [AGENT]);
        let status = store.get_process_record(process).unwrap().status;
        assert_eq!(status, crate::workspace::ProcessStatus::Exited);
        store.ensure_no_leftover_agent(thread, &unclear).unwrap();
    }
}

#[test]
fn a_start_ends_what_the_last_service_left_and_names_what_it_could_not() {
    for clear in [true, false] {
        let (temp, store, thread, process) = chat("/opt/my/claude");
        from_before(&store, process);
        store
            .conn
            .execute(
                "INSERT INTO provider_inputs (id, provider, thread_id, process_id, input_kind,
                    delivery, provider_input, state, created_at, updated_at)
                 VALUES ('one', 'claude', ?1, ?2, 'user', 'auto', 'Go', 'acknowledged', '1', '1')",
                [thread, process],
            )
            .unwrap();
        let mut program = agent();
        if !clear {
            program.mark = None;
        }
        let machine = Machine::with(&[program]);
        reconcile_managed_sessions(&paths(&temp), &machine).unwrap();

        // Either way the chat says that its turn was cut off.
        assert_eq!(store.list_chat_stops(false).unwrap().len(), 1);
        let status = store.get_process_record(process).unwrap().status;
        let said: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM provider_events
                  WHERE chat_thread_id = ?1 AND normalized_payload_json LIKE '%process 4242%'",
                [thread],
                |row| row.get(0),
            )
            .unwrap();
        if clear {
            assert_eq!(machine.ended(), [AGENT]);
            assert_ne!(status, crate::workspace::ProcessStatus::Running);
            assert_eq!(said, 0);
        } else {
            assert!(machine.ended().is_empty());
            assert_eq!(status, crate::workspace::ProcessStatus::Running);
            assert_eq!(said, 1);
        }
    }
}

const FIXTURE: &str = "ARCHDUCTOR_LEFTOVER_FIXTURE";

#[test]
fn stand_in_agent() {
    if std::env::var_os(FIXTURE).is_some() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// With a real process, which only the machines of the checks start and end.
#[cfg(unix)]
#[test]
fn a_real_process_is_ended_by_its_mark_and_another_is_not() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    for ours in [true, false] {
        let (_temp, store, thread, process) = chat("/opt/my/claude");
        let mark = store.saved_session(process).unwrap().mark.unwrap();
        let given = if ours { mark.as_str() } else { "another" };
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "leftover::tests::stand_in_agent"])
            .env(FIXTURE, "1")
            .env(MARK, given)
            .stdout(std::process::Stdio::null());
        crate::platform::configure_new_process_group(&mut command);
        let mut child = command.spawn().unwrap();
        store
            .update_session_process_pid(process, child.id())
            .unwrap();
        // The service that started it had this process id before.
        store
            .conn
            .execute("UPDATE processes SET service_run = 'earlier'", [])
            .unwrap();
        let settled = store.ensure_no_leftover_agent(thread, &System);
        let running = child.try_wait().unwrap().is_none();
        if running {
            child.kill().unwrap();
        }
        child.wait().unwrap();
        assert_eq!(settled.is_ok(), ours, "{settled:?}");
        assert_eq!(running, !ours);
    }
}
