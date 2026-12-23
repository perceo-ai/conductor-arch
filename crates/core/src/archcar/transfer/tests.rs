//! The orchestration against scripted daemons: no socket, no git.

use std::cell::RefCell;
use std::time::Duration;

use super::scripted::{repository, ScriptedDaemon};
use super::source::{stop_sessions, Chat};
use super::*;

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
    for scenario in ["survivors", "kill error", "ack", "wrong session", "clean"] {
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

fn run(
    source: &RefCell<ScriptedDaemon>,
    target: &RefCell<ScriptedDaemon>,
    force: bool,
    progress: &mut Progress,
    events: &mut Vec<Event>,
) -> Result<Moved> {
    let answer = |daemon: &RefCell<ScriptedDaemon>, request: ArchcarRequest| {
        let asked = format!("{request:?}");
        daemon
            .borrow_mut()
            .answer(request)
            .ok_or_else(|| anyhow::anyhow!("the scripted daemon has no answer for {asked}"))
    };
    let source_wire = |request| answer(source, request);
    let target_wire = |request| answer(target, request);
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
    let source = RefCell::new(ScriptedDaemon::with_workspace());
    let target = RefCell::new(ScriptedDaemon {
        token: "target-token",
        repositories: vec![repository("my-app")],
        ..ScriptedDaemon::default()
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
    let order = |name| {
        source
            .asked
            .iter()
            .position(|asked| *asked == name)
            .unwrap()
    };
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
    let source = RefCell::new(ScriptedDaemon::with_workspace());
    let target = RefCell::new(ScriptedDaemon {
        token: "target-token",
        repositories: vec![repository("app")],
        ..ScriptedDaemon::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let error = run(&source, &target, false, &mut progress, &mut events).unwrap_err();
    assert!(matches!(error, TransferError::LiveSessions { .. }));
    assert_eq!(progress, Progress::default());
    assert!(!source.borrow().asked.contains(&"push"));
    assert!(target
        .borrow()
        .asked
        .iter()
        .all(|asked| *asked == "identity"));
}

#[test]
fn a_target_without_a_clone_is_a_typed_refusal_that_leaves_the_source_active() {
    let source = RefCell::new(ScriptedDaemon::with_workspace());
    let target = RefCell::new(ScriptedDaemon {
        token: "target-token",
        ..ScriptedDaemon::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let error = run(&source, &target, true, &mut progress, &mut events).unwrap_err();
    let TransferError::MissingRepository { repository_url, .. } = &error else {
        panic!("expected MissingRepository, got {error:?}");
    };
    assert_eq!(repository_url, "git@github.com:perceo/app.git");
    assert!(error
        .to_string()
        .starts_with("dst: no repository here has remote"));
    assert!(progress.finished(Step::Publish) && !progress.finished(Step::Create));
    assert_eq!(source.borrow().workspaces[0].status, "active");
}

#[test]
fn one_daemon_reached_two_ways_is_refused_before_anything_is_read() {
    let source = RefCell::new(ScriptedDaemon::with_workspace());
    let target = RefCell::new(ScriptedDaemon {
        token: "source-token",
        ..ScriptedDaemon::default()
    });
    let (mut progress, mut events) = (Progress::default(), Vec::new());
    let error = run(&source, &target, true, &mut progress, &mut events).unwrap_err();
    assert!(matches!(error, TransferError::SameDaemon { .. }));
    assert!(error
        .to_string()
        .contains("are the same daemon reached two ways"));
    assert_eq!(source.borrow().asked, ["identity"]);
}
