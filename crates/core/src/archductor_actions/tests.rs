use std::path::Path;

use super::{ArchductorAction, ArchductorActionKind as Kind, KEPT};
use crate::archcar::protocol::{ArchcarInputKind, ArchcarRequest, ArchcarResponse};
use crate::session_kind::SessionKind;
use crate::ship::run::{ShipState, StartedBy};
use crate::workspace::{ProcessStatus, WorkspaceStore};

/// A store with one workspace (`berlin`), one chat in it and one Archductor.
struct Install {
    _temp: tempfile::TempDir,
    store: WorkspaceStore,
    chat: i64,
    archductor: i64,
    own_chat: i64,
}

fn install() -> Install {
    let temp = tempfile::tempdir().unwrap();
    let store = WorkspaceStore::open(temp.path().join("state.db")).unwrap();
    add_workspace(&store, temp.path(), 100, "berlin", "1000");
    let chat = store
        .create_chat_thread("berlin", "claude", "Fix login", None)
        .unwrap()
        .id;
    let archductor = store.create_archductor("Captain", None).unwrap();
    Install {
        _temp: temp,
        store,
        chat,
        archductor: archductor.id,
        own_chat: archductor.thread_id,
    }
}

fn add_workspace(store: &WorkspaceStore, root: &Path, id: i64, name: &str, created_at: &str) {
    store
        .conn
        .execute(
            "INSERT OR IGNORE INTO repositories
               (id, name, root_path, default_branch, workspace_parent_path, created_at, updated_at)
             VALUES (50, 'demo', '/demo', 'main', '/demo-workspaces', '1', '1')",
            [],
        )
        .unwrap();
    store
        .conn
        .execute(
            "INSERT INTO workspaces
               (id, repository_id, name, path, branch, base_ref, port_base, status,
                created_at, updated_at)
             VALUES (?1, 50, ?2, ?3, 'b', 'main', 4000, 'active', ?4, ?4)",
            rusqlite::params![id, name, root.join(name).to_string_lossy(), created_at],
        )
        .unwrap();
}

impl Install {
    fn act(&self, request: &ArchcarRequest, response: &ArchcarResponse) {
        let pending = self
            .store
            .pending_archductor_action(self.archductor, request)
            .unwrap();
        if let Some(pending) = pending {
            self.store
                .finish_archductor_action(pending, response)
                .unwrap();
        }
    }

    fn say(&self, thread_id: i64, input: &str) {
        self.act(&message(thread_id, input), &done());
    }

    fn actions(&self) -> Vec<ArchductorAction> {
        self.store
            .list_archductor_actions(self.archductor, 5)
            .unwrap()
    }

    fn kinds(&self) -> Vec<Kind> {
        self.actions().iter().map(|action| action.kind).collect()
    }
}

fn message(thread_id: i64, input: &str) -> ArchcarRequest {
    ArchcarRequest::QueueChatInput {
        thread_id,
        input: input.to_owned(),
        visible_input: None,
        kind: ArchcarInputKind::User,
        session_kind: SessionKind::CLAUDE,
        verbatim: true,
        from_agent: true,
    }
}

fn done() -> ArchcarResponse {
    ArchcarResponse::WorkspaceUpdated {
        name: "berlin".to_owned(),
    }
}

fn start(install: &Install) -> ArchcarRequest {
    ArchcarRequest::EnsureChatThreadSession {
        workspace: "berlin".to_owned(),
        thread_id: install.chat,
        kind: SessionKind::CLAUDE,
        harness: None,
    }
}

#[test]
fn a_message_is_told_with_its_chat_and_how_it_starts() {
    let install = install();
    install.say(
        install.chat,
        "\n  Please rebase onto main.\nThen run the tests.",
    );
    let actions = install.actions();
    let [action] = actions.as_slice() else {
        panic!("one action, not {actions:?}");
    };
    assert_eq!(action.kind, Kind::SentMessage);
    assert_eq!(action.workspace.as_deref(), Some("berlin"));
    assert_eq!(action.thread_id, Some(install.chat));
    assert_eq!(action.chat_title.as_deref(), Some("Fix login"));
    assert_eq!(action.detail.as_deref(), Some("Please rebase onto main."));
}

#[test]
fn a_long_message_is_clipped_between_characters() {
    let install = install();
    install.say(install.chat, &"é".repeat(400));
    let detail = install.actions()[0].detail.clone().unwrap();
    assert_eq!(detail.chars().count(), super::DETAIL_CHARS + 1);
    assert!(detail.ends_with('\u{2026}'));
}

#[test]
fn only_what_succeeded_and_changed_something_counts() {
    let install = install();
    install.act(
        &message(install.chat, "Go on"),
        &ArchcarResponse::Error {
            message: "no".to_owned(),
        },
    );
    install.act(&ArchcarRequest::ListWorkspaces, &done());
    install.say(install.own_chat, "a note to itself");
    assert!(install.actions().is_empty());
}

#[test]
fn the_latest_five_come_newest_first_and_old_ones_go() {
    let install = install();
    for round in 0..KEPT + 3 {
        install.say(install.chat, &format!("message {round}"));
    }
    let details: Vec<String> = install
        .actions()
        .into_iter()
        .filter_map(|action| action.detail)
        .collect();
    let newest = KEPT + 2;
    let expected: Vec<String> = (0..5)
        .map(|back| format!("message {}", newest - back))
        .collect();
    assert_eq!(details, expected);
    let kept: i64 = install
        .store
        .conn
        .query_row("SELECT COUNT(*) FROM archductor_actions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, KEPT as i64);
}

#[test]
fn starting_an_agent_to_send_to_it_is_one_action() {
    let install = install();
    install.act(&start(&install), &done());
    assert_eq!(install.kinds(), [Kind::StartedAgent]);
    install.say(install.chat, "Go on");
    assert_eq!(install.kinds(), [Kind::SentMessage]);
}

#[test]
fn asking_for_an_agent_that_runs_starts_nothing() {
    let install = install();
    install
        .store
        .conn
        .execute(
            "INSERT INTO processes
               (id, workspace_id, chat_thread_id, kind, command, pid, log_path, status, started_at)
             VALUES (9, 100, ?1, 'claude', 'claude', 1, '/log', ?2, '1')",
            rusqlite::params![install.chat, ProcessStatus::Running.as_str()],
        )
        .unwrap();
    install.act(&start(&install), &done());
    assert!(install.actions().is_empty());

    // The session leads back to its chat.
    install.act(&ArchcarRequest::KillSession { session_id: 9 }, &done());
    let action = install.actions().remove(0);
    assert_eq!(action.kind, Kind::StoppedAgent);
    assert_eq!(action.thread_id, Some(install.chat));
}

#[test]
fn a_renamed_workspace_shows_its_new_name_everywhere() {
    let install = install();
    install.say(install.chat, "Go on");
    let rename = ArchcarRequest::RenameWorkspace {
        workspace: "berlin".to_owned(),
        new_name: "paris".to_owned(),
    };
    let pending = install
        .store
        .pending_archductor_action(install.archductor, &rename)
        .unwrap()
        .unwrap();
    install
        .store
        .conn
        .execute("UPDATE workspaces SET name = 'paris' WHERE id = 100", [])
        .unwrap();
    install
        .store
        .finish_archductor_action(pending, &done())
        .unwrap();
    let actions = install.actions();
    assert_eq!(actions[0].kind, Kind::RenamedWorkspace);
    assert_eq!(actions[0].detail.as_deref(), Some("berlin"));
    let names: Vec<_> = actions.iter().map(|a| a.workspace.as_deref()).collect();
    assert_eq!(names, [Some("paris"), Some("paris")]);
}

#[test]
fn a_workspace_that_opens_at_once_counts_as_created() {
    let install = install();
    add_workspace(&install.store, install._temp.path(), 200, "oslo", "2000");
    let request = ArchcarRequest::StartWorkspace {
        repository: "demo".to_owned(),
        name: "oslo".to_owned(),
        branch: String::new(),
        base_ref: None,
        first_message: None,
        request_id: None,
    };
    let refused = ArchcarResponse::Error {
        message: "no".to_owned(),
    };
    install.act(&request, &refused);
    assert!(install.actions().is_empty());

    let started = ArchcarResponse::WorkspaceStarted {
        name: "oslo".to_owned(),
        thread_id: None,
    };
    install.act(&request, &started);
    let actions = install.actions();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].kind, Kind::CreatedWorkspace);
    assert_eq!(actions[0].workspace.as_deref(), Some("oslo"));
}

/// Ids are handed out again after a delete. A new chat that got the old
/// one's id is not where the message went.
#[test]
fn a_new_chat_with_an_old_id_is_not_taken_for_the_old_one() {
    let install = install();
    install.say(install.chat, "Go on");
    let later = "99999999999";
    for (table, id) in [("workspaces", 100), ("chat_threads", install.chat)] {
        install
            .store
            .conn
            .execute(
                &format!("UPDATE {table} SET created_at = ?1 WHERE id = ?2"),
                rusqlite::params![later, id],
            )
            .unwrap();
    }
    install
        .store
        .conn
        .execute("UPDATE workspaces SET name = 'lima' WHERE id = 100", [])
        .unwrap();
    let action = install.actions().remove(0);
    assert_eq!(
        action.workspace.as_deref(),
        Some("berlin"),
        "as it was called"
    );
    assert_eq!(action.chat_title.as_deref(), Some("Fix login"));
    assert_eq!(action.thread_id, None, "nothing to open");
}

#[test]
fn only_a_shipment_that_was_going_on_can_be_stopped() {
    let install = install();
    let store = &install.store;
    let stop = ArchcarRequest::StopShipping {
        workspace: "berlin".to_owned(),
    };
    let answer = || ArchcarResponse::ShipRun {
        workspace: "berlin".to_owned(),
        run: store.latest_ship_run("berlin").unwrap(),
    };
    install.act(&stop, &answer());
    assert!(install.actions().is_empty(), "nothing was being shipped");

    let begin = |now| {
        store
            .start_ship_run("berlin", install.chat, StartedBy::PersonInApp, now)
            .unwrap()
    };
    let pending = || {
        store
            .pending_archductor_action(install.archductor, &stop)
            .unwrap()
    };
    begin(100);
    let stopping = pending().expect("a shipment to stop");
    store.stop_ship_run("berlin", 110).unwrap();
    store.finish_archductor_action(stopping, &answer()).unwrap();
    let actions = install.actions();
    assert_eq!(install.kinds(), [Kind::StoppedShipping]);
    assert_eq!(actions[0].workspace.as_deref(), Some("berlin"));

    install.act(&stop, &answer());
    assert_eq!(install.kinds().len(), 1, "it was stopped already");

    // It merges between the look and the stop.
    let mut run = begin(120);
    let stopping = pending().expect("a shipment to stop");
    run.state = ShipState::Merged;
    assert!(store.save_ship_run(&run, 130).unwrap());
    store.finish_archductor_action(stopping, &answer()).unwrap();
    assert_eq!(install.kinds().len(), 1, "it was not stopped");
}

#[test]
fn a_deleted_archductor_leaves_no_actions_to_the_next() {
    let install = install();
    install.say(install.chat, "Go on");
    install.store.delete_archductor(install.archductor).unwrap();
    let left: i64 = install
        .store
        .conn
        .query_row("SELECT COUNT(*) FROM archductor_actions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_kind_from_a_newer_service_still_reads() {
    let action: ArchductorAction =
        serde_json::from_str(r#"{"id":1,"kind":"launched_a_rocket","at":"5"}"#).unwrap();
    assert_eq!(action.kind, Kind::Other);
    for kind in [
        Kind::SentMessage,
        Kind::InterruptedAgent,
        Kind::StoppedShipping,
        Kind::Other,
    ] {
        assert_eq!(Kind::parse(kind.as_str()), kind);
        assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
    }
}
