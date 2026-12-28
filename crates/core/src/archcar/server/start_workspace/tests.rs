use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use super::*;
use crate::archcar::protocol::ArchcarInputKind;
use crate::archcar::server::GitFactCache;
use crate::repository::{AddRepository, RepositoryStore};
use crate::session_kind::SessionKind;
use crate::workspace::CreateWorkspace;
use crate::workspace_start::{WorkspaceFirstMessage, WorkspacePreparing};

fn asked(name: &str, base_ref: &str, text: &str, request_id: Option<&str>) -> WorkspaceStart {
    WorkspaceStart {
        input: CreateWorkspace {
            repository_name: "demo".to_owned(),
            name: name.to_owned(),
            branch: if name.is_empty() {
                String::new()
            } else {
                format!("t/{name}")
            },
            base_ref: Some(base_ref.to_owned()),
        },
        first_message: Some(WorkspaceFirstMessage {
            text: text.to_owned(),
            kind: SessionKind::CLAUDE,
            model: Some("some-model".to_owned()),
        }),
        request_id: request_id.map(str::to_owned),
    }
}

struct Bench {
    state: Arc<Mutex<ServerState>>,
    db_path: PathBuf,
    /// The setup script ends once this file is there.
    release: PathBuf,
    _temp: tempfile::TempDir,
}

fn git(repo: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

impl Bench {
    /// A repository whose setup script runs by itself and waits to be let go.
    /// It also ends once this folder or this process is gone, so a test that
    /// fails or is killed leaves no shell behind.
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("demo");
        let release = temp.path().join("release");
        std::fs::create_dir_all(repo.join(".archductor")).unwrap();
        std::fs::write(
            repo.join(".archductor/settings.toml"),
            format!(
                "[scripts]\nsetup = \"while [ -d '{}' ] && [ ! -e '{}' ] && kill -0 {} 2>/dev/null; \
                 do sleep 0.05; done\"\n\n[customization.automation]\nauto_setup = true\n",
                temp.path().display(),
                release.display(),
                std::process::id()
            ),
        )
        .unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "first"]);
        let db_path = temp.path().join("state.db");
        RepositoryStore::open(&db_path)
            .unwrap()
            .add(AddRepository {
                name: Some("demo".to_owned()),
                root_path: repo,
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.path().join("workspaces/demo")),
            })
            .unwrap();
        let state = Arc::new(Mutex::new(ServerState {
            db_path: db_path.clone(),
            logs_dir: temp.path().join("logs"),
            shutting_down: false,
            spawning_pids: HashSet::new(),
            queued_defaults: HashSet::new(),
            queued_threads: HashSet::new(),
            draining_threads: HashSet::new(),
            drain_reruns: HashSet::new(),
            sessions: HashMap::new(),
            subscribers: Vec::new(),
            remote_listen: None,
            git_facts: Arc::new(GitFactCache::default()),
            transcript_facts: Arc::default(),
            attention_cache: None,
            attention_generation: 0,
            attention_sweep: None,
        }));
        Self {
            state,
            db_path,
            release,
            _temp: temp,
        }
    }

    fn start(&self, name: &str, base_ref: &str) -> ArchcarResponse {
        start(&self.state, asked(name, base_ref, "fix the sidebar", None))
    }

    /// Let the setup script end, without a real agent starting after it.
    fn finish_setup(&self, name: &str) {
        self.state.lock().unwrap().shutting_down = true;
        std::fs::write(&self.release, "").unwrap();
        self.wait_for("the end of setup", |bench| bench.preparing(name).is_none());
    }

    fn setup_runs(&self, name: &str) {
        self.wait_for("the setup script", |bench| {
            bench.preparing(name) == Some(WorkspacePreparing::SettingUp)
        });
    }

    fn followed(&self) -> usize {
        let of_this = |(path, _): &&(PathBuf, i64)| *path == self.db_path;
        followed().iter().filter(of_this).count()
    }

    /// A chat with a message waiting, as sending one leaves it.
    fn queue(&self, workspace: &str) -> i64 {
        let store = self.store();
        let chat = store
            .create_chat_thread(workspace, "claude", "c", None)
            .unwrap();
        let kind = ArchcarInputKind::User;
        store
            .enqueue_chat_input(chat.id, "and the tests", None, kind, SessionKind::CLAUDE)
            .unwrap();
        chat.id
    }

    fn agent_started(&self, workspace: &str, thread_id: i64) {
        let store = self.store();
        let id = store.get_workspace_record_by_name(workspace).unwrap().id;
        store
            .conn
            .execute(
                "INSERT INTO processes (workspace_id, chat_thread_id, kind, command, pid,
                                        log_path, status, started_at)
                 VALUES (?1, ?2, 'session', 'x', 1, '/x.log', 'exited', '1')",
                [id, thread_id],
            )
            .unwrap();
    }

    fn store(&self) -> WorkspaceStore {
        WorkspaceStore::open_app(&self.db_path).unwrap()
    }

    fn preparing(&self, name: &str) -> Option<WorkspacePreparing> {
        let store = self.store();
        let id = store.get_workspace_record_by_name(name).ok()?.id;
        store.workspaces_preparing().unwrap().remove(&id)
    }

    fn wait_for(&self, what: &str, holds: impl Fn(&Self) -> bool) {
        let limit = Instant::now() + Duration::from_secs(30);
        while !holds(self) {
            assert!(Instant::now() < limit, "never came: {what}");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Nothing may wait for the script, or start an agent, after the test.
        self.state.lock().unwrap().shutting_down = true;
        let _ = std::fs::write(&self.release, "");
    }
}

#[test]
fn the_message_is_there_at_once_and_waits_for_the_setup_script() {
    let bench = Bench::new();
    let ArchcarResponse::WorkspaceStarted {
        name,
        thread_id: Some(thread_id),
    } = bench.start("berlin", "main")
    else {
        panic!("the workspace starts with its chat");
    };
    assert_eq!(name, "berlin");
    let store = bench.store();
    let queued = store.list_queued_chat_inputs(thread_id).unwrap();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].input.starts_with("fix the sidebar"));
    let thread = store.get_chat_thread_record(thread_id).unwrap();
    assert_eq!(thread.model.as_deref(), Some("some-model"));

    bench.wait_for("the setup script", |bench| {
        bench.preparing("berlin") == Some(WorkspacePreparing::SettingUp)
    });
    drain_queued_input_for_thread(&bench.state, thread_id);
    assert_eq!(store.list_queued_chat_inputs(thread_id).unwrap().len(), 1);
    assert!(bench.state.lock().unwrap().queued_threads.is_empty());

    bench.finish_setup("berlin");
    assert!(!store.chat_waits_for_workspace(thread_id).unwrap());
}

#[test]
fn a_workspace_that_cannot_be_made_says_why_and_keeps_the_message() {
    let bench = Bench::new();
    let ArchcarResponse::WorkspaceStarted {
        thread_id: Some(thread_id),
        ..
    } = bench.start("berlin", "no-such-base")
    else {
        panic!("the workspace is recorded before its base is looked for");
    };
    bench.wait_for("the failure", |bench| {
        matches!(
            bench.preparing("berlin"),
            Some(WorkspacePreparing::Failed {
                reason: Some(_),
                has_files: false,
            })
        )
    });
    let store = bench.store();
    assert!(store.chat_waits_for_workspace(thread_id).unwrap());
    assert!(store.workspace_is_unmade("berlin").unwrap());
    assert_eq!(store.list_queued_chat_inputs(thread_id).unwrap().len(), 1);
}

#[test]
fn what_is_wrong_before_anything_is_recorded_is_the_answer() {
    let bench = Bench::new();
    assert!(matches!(
        bench.start("no/slashes", "main"),
        ArchcarResponse::Error { .. }
    ));
    assert!(bench.store().list().unwrap().is_empty());
}

#[test]
fn every_chat_of_the_workspace_waits_and_one_follower_sees_to_them() {
    let bench = Bench::new();
    bench.start("berlin", "main");
    bench.setup_runs("berlin");
    let second = bench.queue("berlin");
    drain_queued_input_for_thread(&bench.state, second);
    let store = bench.store();
    assert!(store.chat_waits_for_workspace(second).unwrap());
    let id = store.get_workspace_record_by_name("berlin").unwrap().id;
    assert_eq!(store.chats_with_queue(id).unwrap().len(), 2);
    bench.wait_for("the follower", |bench| bench.followed() == 1);
    bench.finish_setup("berlin");
    bench.wait_for("the end of following", |bench| bench.followed() == 0);
}

#[test]
fn setup_that_runs_again_is_followed_for_a_new_chat_and_holds_no_old_one() {
    let bench = Bench::new();
    let old = {
        std::fs::write(&bench.release, "").unwrap();
        bench.start("berlin", "main");
        bench.wait_for("a ready workspace", |bench| {
            let store = bench.store();
            store
                .get_workspace_record_by_name("berlin")
                .is_ok_and(|workspace| workspace.status == "active")
                && bench.preparing("berlin").is_none()
        });
        let old = bench.queue("berlin");
        bench.agent_started("berlin", old);
        old
    };
    std::fs::remove_file(&bench.release).unwrap();
    let store = open_lifecycle_workspace_store(&bench.state).unwrap();
    store.setup_workspace("berlin").unwrap();
    let new = bench.queue("berlin");
    assert!(!store.chat_waits_for_workspace(old).unwrap());
    assert!(store.chat_waits_for_workspace(new).unwrap());
    // Opening the chat starts its agent, which does not end the wait.
    bench.agent_started("berlin", new);
    assert!(store.chat_waits_for_workspace(new).unwrap());
    drain_queued_input_for_thread(&bench.state, new);
    bench.wait_for("the follower", |bench| bench.followed() == 1);
    bench.finish_setup("berlin");
}

#[test]
fn a_setup_script_whose_end_nobody_recorded_stops_holding_messages() {
    let bench = Bench::new();
    bench.start("berlin", "main");
    bench.setup_runs("berlin");
    let store = bench.store();
    // A process id no process can have.
    store
        .conn
        .execute(
            "UPDATE processes SET pid = 2147483646 WHERE kind = 'setup'",
            [],
        )
        .unwrap();
    let id = store.get_workspace_record_by_name("berlin").unwrap().id;
    assert_eq!(store.dead_setups(id).unwrap().len(), 1);
    assert!(wait_until_ready(&bench.state, id));
}

#[test]
fn a_request_sent_twice_makes_one_workspace() {
    let bench = Bench::new();
    let ask = || start(&bench.state, asked("", "main", "fix it", Some("one")));
    let first = ask();
    assert!(matches!(
        first,
        ArchcarResponse::WorkspaceStarted {
            thread_id: Some(_),
            ..
        }
    ));
    assert_eq!(ask(), first);
    let store = bench.store();
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(store.list_queued_chat_thread_ids().unwrap().len(), 1);
    start(&bench.state, asked("", "main", "fix it", Some("two")));
    assert_eq!(bench.store().list().unwrap().len(), 2);
}

#[test]
fn a_message_that_cannot_be_recorded_leaves_no_workspace() {
    let bench = Bench::new();
    let refused = start(&bench.state, asked("berlin", "main", "  ", Some("one")));
    assert!(
        matches!(refused, ArchcarResponse::Error { .. }),
        "{refused:?}"
    );
    let store = bench.store();
    assert!(store.list().unwrap().is_empty());
    assert!(store.list_queued_chat_thread_ids().unwrap().is_empty());
    // The same request may be tried again.
    let made = start(&bench.state, asked("berlin", "main", "fix it", Some("one")));
    assert!(
        matches!(made, ArchcarResponse::WorkspaceStarted { .. }),
        "{made:?}"
    );
}

#[test]
fn a_job_from_before_a_restart_is_finished_with_its_message_and_setup() {
    let bench = Bench::new();
    let request = asked("berlin", "main", "fix it", Some("one"));
    let store = open_lifecycle_workspace_store(&bench.state).unwrap();
    let (job, claim) = store
        .insert_start_job(
            request.input.clone(),
            request.first_message.clone(),
            Some("one"),
        )
        .unwrap()
        .unwrap();
    std::mem::forget(claim);
    // As the program that ran in this process before an in-place restart.
    let pid = std::process::id();
    let since = crate::platform::process_start_time(pid).unwrap_or_default();
    store
        .conn
        .execute(
            "UPDATE workspace_lifecycle_jobs SET claimed_by = ?1 WHERE id = ?2",
            rusqlite::params![format!("{pid}:{since}:another-0"), job],
        )
        .unwrap();
    carry_on(&bench.state);
    bench.setup_runs("berlin");
    bench.wait_for("somebody to see to its message", |bench| {
        bench.followed() == 1
    });
    let ArchcarResponse::WorkspaceStarted { name, thread_id } = super::start(&bench.state, request)
    else {
        panic!("the request is known");
    };
    assert_eq!((name.as_str(), thread_id.is_some()), ("berlin", true));
    assert_eq!(bench.store().list().unwrap().len(), 1);
    bench.finish_setup("berlin");
}

#[test]
fn a_late_failure_holds_the_first_message_until_another_is_written() {
    let bench = Bench::new();
    let ArchcarResponse::WorkspaceStarted {
        thread_id: Some(thread_id),
        ..
    } = bench.start("berlin", "main")
    else {
        panic!("the workspace starts with its chat");
    };
    bench.setup_runs("berlin");
    bench.finish_setup("berlin");
    let store = bench.store();
    let id = store.get_workspace_record_by_name("berlin").unwrap().id;
    let now = crate::update_check::now_epoch_seconds();
    store
        .conn
        .execute(
            "UPDATE workspaces SET status = 'failed' WHERE id = ?1",
            [id],
        )
        .unwrap();
    store
        .record_workspace_event(id, "berlin", "workspace.create_failed", "no space")
        .unwrap();
    assert!(store.chat_waits_for_workspace(thread_id).unwrap());
    assert_eq!(
        bench.preparing("berlin"),
        Some(WorkspacePreparing::Failed {
            reason: Some("no space".to_owned()),
            has_files: true
        })
    );
    let kind = ArchcarInputKind::User;
    let next = store
        .enqueue_chat_input(thread_id, "go ahead", None, kind, SessionKind::CLAUDE)
        .unwrap();
    store
        .conn
        .execute(
            "UPDATE chat_queued_inputs SET created_at = ?1 WHERE id = ?2",
            rusqlite::params![(now + 5).to_string(), next.id],
        )
        .unwrap();
    assert!(!store.chat_waits_for_workspace(thread_id).unwrap());
    assert_eq!(bench.preparing("berlin"), None);
}

/// Stopped after its files were made: whether its setup script still has to
/// run is told by whether it ever did.
#[test]
fn a_workspace_that_was_interrupted_before_setup_still_gets_it_once() {
    let bench = Bench::new();
    // Its message is not the point here, and must not reach a real agent.
    bench.state.lock().unwrap().shutting_down = true;
    std::fs::write(&bench.release, "").unwrap();
    bench.start("berlin", "main");
    let store = bench.store();
    let setups = || {
        store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM processes WHERE kind = 'setup'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
    };
    let active = |bench: &Bench| {
        let berlin = bench.store().get_workspace_record_by_name("berlin");
        berlin.is_ok_and(|workspace| workspace.status == "active")
    };
    bench.wait_for("a ready workspace", active);
    let interrupted = |forget: &str| {
        store
            .conn
            .execute_batch(&format!(
                "{forget}
                 UPDATE workspaces SET status = 'creating';
                 UPDATE workspace_lifecycle_jobs SET status = 'running', claimed_by = NULL;"
            ))
            .unwrap();
        carry_on(&bench.state);
        bench.wait_for("the rest of the work", active);
    };
    interrupted("DELETE FROM processes WHERE kind = 'setup';");
    assert_eq!(setups(), 1, "it had not run");
    interrupted("");
    assert_eq!(setups(), 1, "it had run");
}

#[test]
fn a_first_message_from_an_agent_says_so_to_the_new_agent_alone() {
    let bench = Bench::new();
    let marked = crate::message_sender::Sender::UnknownAgent.mark("fix the sidebar");
    let ArchcarResponse::WorkspaceStarted {
        thread_id: Some(thread_id),
        ..
    } = start(&bench.state, asked("berlin", "no-such-base", &marked, None))
    else {
        panic!("the workspace is recorded before its base is looked for");
    };
    let store = bench.store();
    let queued = store.list_queued_chat_inputs(thread_id).unwrap();
    assert!(queued[0].input.starts_with(&marked), "{queued:?}");
    assert_eq!(queued[0].visible_input.as_deref(), Some("fix the sidebar"));
    let title = store.get_chat_thread_record(thread_id).unwrap().title;
    assert!(!title.contains("Sent by"), "{title}");
}
