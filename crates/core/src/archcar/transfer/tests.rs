//! The orchestration against scripted daemons: no socket, no git.

use std::cell::RefCell;
use std::time::Duration;

use super::source::{stop_sessions, Chat};
use super::*;
use crate::archcar::protocol::{
    ArchcarChatLiveSession, ArchcarChatSnapshot, ArchcarChatThread, ArchcarRepositorySummary,
    ArchcarWorkspaceSummary, QueuedArchcarInput, WorkspaceChangeScope,
};
use crate::session_kind::SessionKind;
use crate::session_state::AgentSessionState;
use crate::workspace::{ChatMessageRecord, FORKED_MESSAGE_SOURCE};

fn quiet() -> impl FnMut(Event) {
    |_| {}
}

#[test]
fn stop_refuses_survivors_and_errors_before_publishing() {
    let chats = [Chat {
        thread_id: 7,
        provider: "codex".into(),
        title: "Parser".into(),
        updated_at: "1".into(),
        live_session: Some(42),
    }];
    for scenario in [
        "survivors",
        "kill error",
        "ack",
        "wrong session",
        "clean",
    ] {
        let requests = RefCell::new(Vec::new());
        let wire = |request: ArchcarRequest| -> anyhow::Result<ArchcarResponse> {
            match request {
                ArchcarRequest::KillSession { .. } => {
                    requests.borrow_mut().push("kill");
                    Ok(match scenario {
                        "kill error" => ArchcarResponse::Error {
                            message: "kill denied".into(),
                        },
                        "ack" => ArchcarResponse::Ack,
                        _ => ArchcarResponse::SessionKilled {
                            session_id: if scenario == "wrong session" { 99 } else { 42 },
                            pid: 10,
                            exit_code: None,
                            processes: 2,
                            forced: true,
                            survivors: if scenario == "survivors" {
                                vec![123, 456]
                            } else {
                                vec![]
                            },
                            already_exited: false,
                        },
                    })
                }
                other => panic!("unexpected request {other:?}"),
            }
        };
        let source = Endpoint {
            label: "src".into(),
            address: "src:1".into(),
            wire: &wire,
        };
        let result = stop_sessions(&source, "parser", &chats, true, &mut quiet());
        match scenario {
            "survivors" | "kill error" | "ack" | "wrong session" => {
                let message = result.unwrap_err().to_string();
                let expected = match scenario {
                    "survivors" => "123, 456",
                    "kill error" => "kill denied",
                    _ => "did not confirm",
                };
                assert!(message.contains(expected), "{message}");
            }
            _ => assert!(result.is_ok()),
        }
        assert_eq!(*requests.borrow(), ["kill"]);
    }
}

#[test]
fn a_live_session_refuses_an_unforced_move_and_names_it() {
    let chats = [Chat {
        thread_id: 7,
        provider: "codex".into(),
        title: "Parser".into(),
        updated_at: "1".into(),
        live_session: Some(42),
    }];
    let wire = |request: ArchcarRequest| -> anyhow::Result<ArchcarResponse> {
        panic!("nothing may be asked before the refusal: {request:?}")
    };
    let source = Endpoint {
        label: "src".into(),
        address: "src:1".into(),
        wire: &wire,
    };
    let error = stop_sessions(&source, "parser", &chats, false, &mut quiet()).unwrap_err();
    assert!(error.left_everything_alone());
    let TransferError::LiveSessions { sessions, .. } = &error else {
        panic!("expected LiveSessions, got {error:?}");
    };
    assert_eq!(sessions[0].session_id, 42);
    let text = error.to_string();
    assert!(text.contains("session 42 (codex, \"Parser\")"), "{text}");
    assert!(text.contains("--force") && text.contains("Nothing has been pushed"));
}

#[test]
fn the_resume_message_replays_a_pending_ask_and_otherwise_says_continue() {
    let said = |role: &str, content: &str| ArchcarChatTranscriptMessage {
        role: role.into(),
        content: content.into(),
        created_at: "1".into(),
    };
    let pending = resume_message(
        &[said("assistant", "Done."), said("user", " Now add tests ")],
        "src",
        "dst",
        Some("0123456789abcdef"),
    );
    assert!(pending.starts_with(
        "This conversation moved from daemon src to dst; the branch is at 0123456789ab."
    ));
    assert!(pending.ends_with("\n\nNow add tests"));

    let idle = resume_message(&[said("assistant", "Done.")], "src", "dst", None);
    assert!(idle.contains("the branch has been pushed"));
    assert!(idle.contains("Pick up where you left off"));
    assert_eq!(idle, resume_message(&[], "src", "dst", Some("  ")));
}

#[test]
fn repository_urls_match_by_their_tail_across_forms() {
    for url in [
        "git@github.com:Perceo/App.git",
        "https://github.com/perceo/app",
        "ssh://git@github.com:22/perceo/app.git/",
    ] {
        assert_eq!(repository_url_tail(url), "perceo/app", "{url}");
    }
    assert_eq!(repository_url_tail(""), "");
}

#[test]
fn abbreviated_commits_match_only_on_a_real_shared_prefix() {
    assert!(commits_match("0123abc", "0123ABCdef99"));
    assert!(!commits_match("0123ab", "0123ab"), "too short to trust");
    assert!(!commits_match("0123abc", "0123abd"));
    assert!(!commits_match("not-a-sha", "not-a-sha"));
}

/// One daemon, as much of it as a move touches.
#[derive(Default)]
struct Machine {
    token: &'static str,
    repositories: Vec<ArchcarRepositorySummary>,
    workspaces: Vec<ArchcarWorkspaceSummary>,
    threads: Vec<ArchcarChatThread>,
    messages: Vec<ChatMessageRecord>,
    live_session: Option<i64>,
    asked: Vec<&'static str>,
}

fn repository(name: &str) -> ArchcarRepositorySummary {
    ArchcarRepositorySummary {
        id: 1,
        name: name.into(),
        root_path: format!("/repos/{name}"),
        default_branch: "main".into(),
        remote_name: "origin".into(),
        remote_url: Some("git@github.com:perceo/app.git".into()),
        active_workspaces: 0,
        total_workspaces: 0,
    }
}

fn workspace(name: &str, repository: &str) -> ArchcarWorkspaceSummary {
    serde_json::from_value(serde_json::json!({
        "id": 1, "name": name, "repository_name": repository, "path": format!("/w/{name}"),
        "branch": "feature/parser", "base_ref": "origin/main", "status": "active",
        "open_todos": 0, "active_sessions": 0, "run_running": false, "changed_files": 0,
        "diff_additions": 0, "diff_deletions": 0, "updated_at": "1",
    }))
    .unwrap()
}

fn thread(id: i64) -> ArchcarChatThread {
    ArchcarChatThread {
        id,
        provider: "codex".into(),
        title: "Parser".into(),
        status: "active".into(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: "10".into(),
        archived_at: None,
    }
}

fn message(role: &str, content: &str, source: &str) -> ChatMessageRecord {
    ChatMessageRecord {
        id: 1,
        thread_id: 1,
        role: role.into(),
        content: content.into(),
        source: source.into(),
        timeline_seq: None,
        created_at: "1".into(),
        updated_at: "1".into(),
    }
}

impl Machine {
    fn answer(&mut self, request: ArchcarRequest) -> ArchcarResponse {
        use ArchcarRequest as Q;
        use ArchcarResponse as A;
        let (name, reply) = match request {
            Q::GetRemoteAccess => (
                "identity",
                A::RemoteAccess {
                    listen: None,
                    token: self.token.into(),
                    token_path: "/state/archcar.token".into(),
                },
            ),
            Q::ListWorkspaces => (
                "workspaces",
                A::Workspaces {
                    workspaces: self.workspaces.clone(),
                },
            ),
            Q::ListRepositories => (
                "repositories",
                A::Repositories {
                    repositories: self.repositories.clone(),
                    daemon_self_id: None,
                },
            ),
            Q::ListChatThreads { .. } => (
                "threads",
                A::ChatThreads {
                    workspace: String::new(),
                    threads: self.threads.clone(),
                },
            ),
            Q::GetChatSnapshot { thread_id, .. } => (
                "snapshot",
                A::ChatSnapshot {
                    snapshot: ArchcarChatSnapshot {
                        thread_id,
                        messages: self.messages.clone(),
                        events: Vec::new(),
                        provider_events: Vec::new(),
                        queued_inputs: Vec::new(),
                        live_session: self.live_session.map(|session_id| ArchcarChatLiveSession {
                            session_id,
                            status: "running".into(),
                            runtime_state: AgentSessionState::WaitingForInput,
                            ready: true,
                            capabilities: None,
                        }),
                        approval_mode: None,
                    },
                },
            ),
            Q::KillSession { session_id } => {
                self.live_session = None;
                (
                    "kill",
                    A::SessionKilled {
                        session_id,
                        pid: 1,
                        exit_code: None,
                        processes: 1,
                        forced: false,
                        survivors: Vec::new(),
                        already_exited: false,
                    },
                )
            }
            Q::GetChatTranscript { thread_id } => (
                "transcript",
                A::ChatTranscript {
                    thread_id,
                    title: "Parser".into(),
                    messages: self
                        .messages
                        .iter()
                        .map(|said| ArchcarChatTranscriptMessage {
                            role: said.role.clone(),
                            content: said.content.clone(),
                            created_at: said.created_at.clone(),
                        })
                        .collect(),
                },
            ),
            Q::GetWorkspaceChanges { .. } => (
                "changes",
                A::WorkspaceChanges {
                    workspace: String::new(),
                    scope: WorkspaceChangeScope::Uncommitted,
                    files: Vec::new(),
                },
            ),
            Q::CommitWorkspaceChanges { .. } => (
                "commit",
                A::Error {
                    message: "stage at least one file before committing".into(),
                },
            ),
            Q::PushBranch { .. } => ("push", A::Ack),
            Q::GetRecentCommits { .. } => (
                "head",
                A::RecentCommits {
                    workspace: String::new(),
                    log: "0123abcdef Parser work".into(),
                },
            ),
            Q::ImportWorkspaceFromRemote {
                name,
                branch,
                transcript,
                ..
            } => {
                if self.repositories.is_empty() {
                    return self.note(
                        "import",
                        A::Error {
                            message: format!("{MISSING_REPOSITORY_PREFIX} git@github.com:perceo/app.git"),
                        },
                    );
                }
                let name = name.unwrap_or_default();
                self.workspaces.push(workspace(&name, "app"));
                self.threads.push(thread(5));
                self.messages = transcript
                    .iter()
                    .map(|said| message(&said.role, &said.content, FORKED_MESSAGE_SOURCE))
                    .collect();
                (
                    "import",
                    A::WorkspaceImported {
                        workspace: name,
                        repository: "app".into(),
                        branch,
                        thread_id: Some(5),
                        copied_messages: transcript.len(),
                    },
                )
            }
            Q::EnsureChatThreadSession { .. } => {
                self.live_session = Some(77);
                (
                    "session",
                    A::SessionSpawnQueued {
                        workspace: String::new(),
                        kind: SessionKind::new("codex"),
                    },
                )
            }
            Q::QueueChatInput {
                thread_id,
                input,
                kind,
                session_kind,
                ..
            } => {
                // The session takes it at once.
                self.messages.push(message("user", &input, "user"));
                (
                    "queue",
                    A::QueuedChatInput {
                        input: QueuedArchcarInput {
                            id: 1,
                            thread_id,
                            input,
                            visible_input: None,
                            kind,
                            session_kind,
                            created_at: "1".into(),
                            updated_at: "1".into(),
                        },
                    },
                )
            }
            Q::ArchiveWorkspace { workspace, .. } => {
                for candidate in &mut self.workspaces {
                    if candidate.name == workspace {
                        candidate.status = "archived".into();
                    }
                }
                (
                    "archive",
                    A::WorkspaceUpdated { name: workspace },
                )
            }
            other => panic!("the scripted daemon has no answer for {other:?}"),
        };
        self.note(name, reply)
    }

    fn note(&mut self, name: &'static str, reply: ArchcarResponse) -> ArchcarResponse {
        self.asked.push(name);
        reply
    }
}

fn source_machine() -> Machine {
    Machine {
        token: "source-token",
        repositories: vec![repository("app")],
        workspaces: vec![workspace("berlin", "app")],
        threads: vec![thread(3)],
        messages: vec![message("user", "Wire up the parser", "user")],
        live_session: Some(42),
        asked: Vec::new(),
    }
}

fn run(
    source: &RefCell<Machine>,
    target: &RefCell<Machine>,
    force: bool,
    progress: &mut Progress,
    events: &mut Vec<Event>,
) -> Result<Moved> {
    let source_wire = |request| Ok(source.borrow_mut().answer(request));
    let target_wire = |request| Ok(target.borrow_mut().answer(request));
    let (from, to) = (
        Endpoint {
            label: "src".into(),
            address: "src:7420".into(),
            wire: &source_wire,
        },
        Endpoint {
            label: "dst".into(),
            address: "dst:7420".into(),
            wire: &target_wire,
        },
    );
    transfer(
        Transfer {
            workspace: "berlin",
            source: &from,
            target: &to,
            thread_id: None,
            name: None,
            branch: None,
            clone_into: None,
            force,
            pace: Pace {
                poll: Duration::from_millis(1),
                patience: Duration::from_millis(200),
            },
        },
        progress,
        &mut |event| events.push(event),
    )
}

#[test]
fn a_forced_move_stops_publishes_creates_resumes_and_only_then_retires() {
    let source = RefCell::new(source_machine());
    let target = RefCell::new(Machine {
        token: "target-token",
        repositories: vec![repository("my-app")],
        ..Machine::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let moved = run(&source, &target, true, &mut progress, &mut events).unwrap();

    assert_eq!(moved.target_workspace, "berlin");
    assert_eq!(moved.target_thread, Some(5));
    assert!(Step::ALL.iter().all(|step| progress.finished(*step)));
    let steps: Vec<Step> = events
        .iter()
        .filter_map(|event| match event {
            Event::Step(step) => Some(*step),
            _ => None,
        })
        .collect();
    assert_eq!(steps, Step::ALL);

    let source = source.borrow();
    let order = |name| source.asked.iter().position(|asked| *asked == name).unwrap();
    assert!(order("kill") < order("push"), "stopped before publishing");
    assert_eq!(source.asked.last(), Some(&"archive"), "retired last");
    assert_eq!(source.workspaces[0].status, "archived");

    let target = target.borrow();
    let handed = target.messages.last().unwrap();
    assert!(handed.content.starts_with(PREAMBLE_PREFIX), "{handed:?}");
    assert!(handed.content.ends_with("Wire up the parser"));
}

#[test]
fn an_unforced_move_of_a_busy_workspace_changes_nothing() {
    let source = RefCell::new(source_machine());
    let target = RefCell::new(Machine {
        token: "target-token",
        repositories: vec![repository("app")],
        ..Machine::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let error = run(&source, &target, false, &mut progress, &mut events).unwrap_err();
    assert!(matches!(error, TransferError::LiveSessions { .. }));
    assert_eq!(progress, Progress::default());
    assert!(!source.borrow().asked.contains(&"push"));
    assert!(target.borrow().asked.iter().all(|asked| *asked == "identity"));
}

#[test]
fn a_target_without_a_clone_is_a_typed_refusal_that_leaves_the_source_active() {
    let source = RefCell::new(source_machine());
    let target = RefCell::new(Machine {
        token: "target-token",
        ..Machine::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let error = run(&source, &target, true, &mut progress, &mut events).unwrap_err();
    let TransferError::MissingRepository { repository_url, .. } = &error else {
        panic!("expected MissingRepository, got {error:?}");
    };
    assert_eq!(repository_url, "git@github.com:perceo/app.git");
    assert!(error.to_string().starts_with("dst: no repository here has remote"));
    assert!(progress.finished(Step::Publish) && !progress.finished(Step::Create));
    assert_eq!(source.borrow().workspaces[0].status, "active");
}

#[test]
fn one_daemon_reached_two_ways_is_refused_before_anything_is_read() {
    let source = RefCell::new(source_machine());
    let target = RefCell::new(Machine {
        token: "source-token",
        ..Machine::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let error = run(&source, &target, true, &mut progress, &mut events).unwrap_err();
    assert!(matches!(error, TransferError::SameDaemon { .. }));
    assert!(error.to_string().contains("are the same daemon reached two ways"));
    assert_eq!(source.borrow().asked, ["identity"]);
}
