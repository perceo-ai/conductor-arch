//! The strip, the Checks panel and the review button, driven through the
//! harness against the fake daemon.

mod parity;

use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarChecksSummary, ArchcarConfiguredCheck, ArchcarEvent,
    ArchcarInputKind, ArchcarRequest, ArchcarResponse, ArchcarWorkspaceSummary,
};
use archductor_core::github_actions::{WorkflowRun, WorkflowRunSummary};
use archductor_core::github_pr::PullRequestCheckCounts;

use crate::domain::pull_request::tests::{REPORT, wire};
use crate::screens::workspace::workbench::{self, model::PanelId, model::limits};
use crate::theme::size;
use crate::state::Route;
use crate::strings::pull_request as copy;
use crate::testing::{FakeDaemon, Harness, HarnessBuilder, fixtures};

const WORKSPACE: &str = "payments-audit";
const PROMPT: &str = "Do the git thing for this workspace.";

/// What the daemon says about the workspace under test.
#[derive(Clone)]
struct Said {
    summary: ArchcarChecksSummary,
    report: String,
    runs: Vec<WorkflowRun>,
    configured: Vec<ArchcarConfiguredCheck>,
    chats: Vec<ArchcarChatThread>,
}

/// A daemon that answers everything this package asks.
struct Bench {
    daemon: FakeDaemon,
    said: Arc<Mutex<Said>>,
}

fn chat(id: i64, provider: &str) -> ArchcarChatThread {
    ArchcarChatThread {
        id,
        provider: provider.to_owned(),
        title: format!("Chat {id}"),
        status: "idle".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: "1766400000".to_owned(),
        archived_at: None,
    }
}

fn run(name: &str, number: i64, status: &str, conclusion: &str) -> WorkflowRun {
    WorkflowRun {
        name: name.to_owned(),
        status: status.to_owned(),
        conclusion: conclusion.to_owned(),
        branch: format!("work/{WORKSPACE}"),
        url: format!("https://example.invalid/runs/{number}"),
        started_at: "1766400000".to_owned(),
        number,
    }
}

fn counts(passed: i64, failed: i64, pending: i64) -> PullRequestCheckCounts {
    PullRequestCheckCounts {
        total: passed + failed + pending,
        passed,
        failed,
        pending,
        skipped: 0,
    }
}

impl Bench {
    fn new() -> Self {
        let daemon = FakeDaemon::with_inventory(fixtures::inventory());
        let said = Arc::new(Mutex::new(Said {
            summary: ArchcarChecksSummary {
                workspace: WORKSPACE.to_owned(),
                ..wire()
            },
            report: String::new(),
            runs: Vec::new(),
            configured: Vec::new(),
            chats: vec![chat(11, "shell"), chat(12, "claude"), chat(13, "codex")],
        }));
        let heard = Arc::clone(&said);
        daemon.respond(move |request| answer(request, &heard.lock().unwrap()));
        Self { daemon, said }
    }

    /// Change the workspace's record in the inventory.
    fn record(self, edit: impl Fn(&mut ArchcarWorkspaceSummary)) -> Self {
        self.daemon.update_inventory(|inventory| {
            for workspace in &mut inventory.workspaces {
                if workspace.name == WORKSPACE {
                    edit(workspace);
                }
            }
        });
        self
    }

    /// Give the workspace a pull request, in the record and in the summary.
    fn pull_request(self, state: &str, checks: &str, tally: PullRequestCheckCounts) -> Self {
        let (state, checks) = (state.to_owned(), checks.to_owned());
        self.say(|said| {
            said.summary.pull_request_number = Some(57);
            said.summary.pull_request_state = Some(state.clone());
            said.summary.pull_request_checks = Some(checks.clone());
            said.summary.pull_request_check_counts = Some(tally);
        });
        self.record(move |workspace| {
            workspace.pull_request_number = Some(57);
            workspace.pull_request_state = Some(state.clone());
            workspace.pull_request_checks = Some(checks.clone());
            workspace.pull_request_check_counts = Some(tally);
            workspace.pull_request_url = Some("https://example.invalid/pull/57".to_owned());
        })
    }

    fn say(&self, edit: impl FnOnce(&mut Said)) {
        edit(&mut self.said.lock().unwrap());
    }

    fn saying(self, edit: impl FnOnce(&mut Said)) -> Self {
        self.say(edit);
        self
    }

    fn builder(&self) -> HarnessBuilder {
        Harness::builder()
            .size(1100.0, 720.0)
            .daemon(self.daemon.clone())
            .route(Route::Workspace {
                name: WORKSPACE.into(),
            })
    }

    /// The workspace with the Checks panel in front: it shares a tab group
    /// with Changes, which is the one on show at first.
    fn open(&self) -> Harness {
        let mut harness = self.builder().start();
        if harness.has("tab-checks") {
            harness.click("tab-checks");
        }
        harness
    }

    /// Open with the Checks panel on show: it shares its group with other
    /// tabs and is not the one in front.
    fn open_checks(&self) -> Harness {
        let mut harness = self.open();
        show_checks(&mut harness);
        harness
    }

    fn asked(&self, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
        self.daemon
            .requests()
            .iter()
            .filter(|request| wanted(request))
            .count()
    }
}

fn show_checks(harness: &mut Harness) {
    harness.change(|app| workbench::update(app, workbench::Msg::Activate(PanelId::Checks)));
}

/// `None` leaves the request to the fake daemon's own inventory.
fn answer(request: &ArchcarRequest, said: &Said) -> Option<ArchcarResponse> {
    Some(match request {
        ArchcarRequest::GetChecksSummary { workspace } => ArchcarResponse::ChecksSummary {
            workspace: workspace.clone(),
            summary: said.summary.clone(),
        },
        ArchcarRequest::GetPullRequestReadiness { workspace } => {
            ArchcarResponse::PullRequestReadiness {
                workspace: workspace.clone(),
                text: said.report.clone(),
            }
        }
        ArchcarRequest::ListWorkflowRuns { workspace } => ArchcarResponse::WorkflowRuns {
            workspace: workspace.clone(),
            summary: WorkflowRunSummary {
                runs: said.runs.clone(),
                failing: 0,
                running: 0,
                succeeded: 0,
                unavailable: None,
            },
        },
        ArchcarRequest::ListWorkspaceChecks { workspace } => ArchcarResponse::WorkspaceChecks {
            workspace: workspace.clone(),
            checks: said.configured.clone(),
        },
        ArchcarRequest::ListChatThreads { workspace } => ArchcarResponse::ChatThreads {
            workspace: workspace.clone(),
            threads: said.chats.clone(),
        },
        ArchcarRequest::CreateChatThread { provider, .. } => ArchcarResponse::ChatThreadCreated {
            thread: chat(99, provider),
        },
        ArchcarRequest::GetWorkspaceGitActionPrompt {
            workspace, action, ..
        } => ArchcarResponse::WorkspaceGitActionPrompt {
            workspace: workspace.clone(),
            action: *action,
            prompt: PROMPT.to_owned(),
            visible_input: "Shown in chat".to_owned(),
        },
        ArchcarRequest::EnsureChatThreadSession { .. }
        | ArchcarRequest::QueueChatInput { .. }
        | ArchcarRequest::RefreshPullRequest { .. } => ArchcarResponse::Ack,
        _ => return None,
    })
}

/// Every state of the action table, as the daemon would report it.
fn states() -> Vec<(&'static str, Bench)> {
    let open = |checks: &str, tally| Bench::new().pull_request("open", checks, tally);
    let passing_report = "Review decision: APPROVED\n\nChecks:\n- build: pass - https://example.invalid/runs/1\n- lint: pass - https://example.invalid/runs/2\n- test: pass\n";
    let running_report = "Review decision: REVIEW_REQUIRED\n\nChecks:\n- build: pass - https://example.invalid/runs/1\n- lint: in_progress\n- test: queued\n";
    vec![
        ("no-changes", Bench::new()),
        (
            "no-pull-request",
            Bench::new()
                .saying(|said| {
                    said.summary.changed_files = 3;
                    said.configured = vec![ArchcarConfiguredCheck {
                        key: "test".to_owned(),
                        label: "Unit tests".to_owned(),
                        command: "make test".to_owned(),
                    }];
                })
                .record(|workspace| {
                    workspace.changed_files = 3;
                    workspace.diff_additions = 40;
                    workspace.diff_deletions = 2;
                }),
        ),
        (
            "uncommitted",
            open("passing", counts(12, 0, 0))
                .saying(|said| said.summary.changed_files = 1)
                .record(|workspace| {
                    workspace.changed_files = 1;
                    workspace.diff_additions = 6;
                }),
        ),
        (
            "unpushed",
            Bench::new().saying(|said| {
                said.summary.source_branch_ahead = 2;
                said.summary.branch_ahead = Some(2);
            }),
        ),
        (
            "checks-running",
            open("pending", counts(7, 0, 5)).saying(|said| {
                said.report = running_report.to_owned();
                said.runs = vec![run("CI", 131, "in_progress", ""), run("Docs", 130, "queued", "")];
            }),
        ),
        (
            "checks-failed",
            open("failing", counts(10, 2, 0)).saying(|said| {
                said.report = REPORT.to_owned();
                said.runs = vec![
                    run("CI", 129, "completed", "failure"),
                    run("Docs", 128, "completed", "success"),
                    run("Nightly", 127, "completed", "cancelled"),
                ];
            }),
        ),
        ("checks-unknown", open("unknown", counts(0, 0, 0))),
        (
            "behind-base",
            open("passing", counts(12, 0, 0)).saying(|said| said.summary.branch_behind = Some(4)),
        ),
        (
            "ready",
            open("passing", counts(12, 0, 0)).saying(|said| {
                said.report = passing_report.to_owned();
                said.runs = vec![run("CI", 133, "completed", "success"), run("Docs", 132, "completed", "success")];
            }),
        ),
        (
            "conflict",
            open("passing", counts(12, 0, 0))
                .saying(|said| said.summary.conflicting_workspaces = 1),
        ),
        ("merged", Bench::new().pull_request("merged", "passing", counts(12, 0, 0))),
        ("closed", Bench::new().pull_request("closed", "passing", counts(12, 0, 0))),
    ]
}

/// The label column of the action table, as the strip draws it.
#[test]
fn every_state_draws_its_action_in_both_themes() {
    let labels = [
        ("no-changes", "Create pull request", false),
        ("no-pull-request", "Create pull request", true),
        ("uncommitted", "Push", true),
        ("unpushed", "Push", true),
        ("checks-running", "Review", true),
        ("checks-failed", "Fix checks", true),
        ("checks-unknown", "Review", true),
        ("behind-base", "Update branch", true),
        ("ready", "Merge", true),
        ("conflict", "Resolve conflicts", true),
        ("merged", "Review", true),
        ("closed", "Review", true),
    ];
    for ((name, bench), (expected, label, enabled)) in states().into_iter().zip(labels) {
        assert_eq!(name, expected);
        let mut dark = bench.open();
        let tree = dark.tree();
        let button = tree.find("pull-request-action").expect("the action button");
        assert_eq!(button.name.as_deref(), Some(label), "{name}");
        assert_eq!(!button.has_state("disabled"), enabled, "{name}");
        // A disabled action says why; an enabled one says it asks the agent.
        let help = button.description.clone().unwrap_or_default();
        if enabled {
            assert!(help.starts_with("Asks the agent in chat"), "{name}: {help:?}");
        } else {
            assert_eq!(help, copy::NOTHING_TO_DO, "{name}");
        }
        // The glyph carries the state in words.
        let glyph = tree.find("pull-request-glyph").expect("the state glyph");
        assert!(glyph.name.as_deref().is_some_and(|name| !name.is_empty()), "{name}");
        // The strip is its whole band: it starts where its group does and
        // ends on the line above the tabs under it, with its row centred.
        // Any room left over showed as a gap between the two.
        let strip = tree.find("pull-request-strip").expect("the strip").bounds;
        let band = tree.find("leaf-code-2").expect("the strip's group").bounds;
        let tabs = tree.find("tabs-code-3").expect("the tab bar under it").bounds;
        assert!((strip[1] - band[1]).abs() < 0.5 && (strip[3] - band[3]).abs() < 0.5, "{name}: {strip:?} in {band:?}");
        assert!((strip[3] - limits::STRIP_HEIGHT).abs() < 0.5, "{name}: {strip:?}");
        // It is the chat tab bar's twin across the pane: the two start on
        // one line and their bottom rules are one line too.
        let chat_tabs = dark
            .keys()
            .into_iter()
            .find(|key| key.starts_with("chat-strip-"))
            .and_then(|key| dark.rect(&key))
            .expect("the chat tab bar");
        assert!((chat_tabs[1] - strip[1]).abs() < 0.5, "{name}: {chat_tabs:?} {strip:?}");
        assert!(
            (chat_tabs[1] + chat_tabs[3] - (strip[1] + strip[3] + size::BORDER)).abs() < 0.5,
            "{name}: the chat tab bar {chat_tabs:?} and the strip {strip:?} end on one line"
        );
        assert!(
            (tabs[1] - (strip[1] + strip[3] + size::BORDER)).abs() < 0.5,
            "{name}: only a hairline between the strip and the tabs: {strip:?} {tabs:?}"
        );
        let middle = strip[1] + strip[3] / 2.0;
        for key in ["pull-request-glyph", "pull-request-title", "pull-request-action"] {
            let part = tree.find(key).unwrap_or_else(|| panic!("{name}: no {key}")).bounds;
            assert!((part[1] + part[3] / 2.0 - middle).abs() < 1.0, "{name}: {key} is centred in the band: {part:?}");
            assert!(part[1] >= strip[1] && part[1] + part[3] <= strip[1] + strip[3], "{name}: {key} fits the band");
        }
        // The button is the height of an icon button, Electron's 24 px: the
        // smallest a target may be, and well inside the band.
        let action = button.bounds;
        assert!((action[3] - size::ICON_BUTTON).abs() < 0.5, "{name}: {action:?}");
        // Fold the terminal dock away: these pictures are of the strip and
        // the panel.
        dark.click("dock-toggle");
        assert!(dark.snapshot(&format!("pull-request-{name}-dark")).exists());
        dark.dump_tree(&format!("pull-request-{name}"));
        dark.assert_accessible();

        let mut light = bench.builder().light().start();
        light.click("dock-toggle");
        assert!(light.snapshot(&format!("pull-request-{name}-light")).exists());
        light.assert_accessible();
    }
}

#[test]
fn pressing_the_action_queues_the_prompt_in_the_chat_on_screen() {
    let bench = Bench::new().pull_request("open", "failing", counts(10, 2, 0));
    let mut harness = bench.open();
    harness.click("pull-request-action");

    let requests = bench.daemon.requests();
    let prompt = requests.iter().find_map(|request| match request {
        ArchcarRequest::GetWorkspaceGitActionPrompt {
            workspace,
            action,
            thread_id,
        } => Some((workspace.as_str(), *action, *thread_id)),
        _ => None,
    });
    // The shell chat is skipped; the first agent chat gets the request.
    let (workspace, action, chat) = prompt.expect("the prompt was asked for");
    assert_eq!((workspace, chat), (WORKSPACE, Some(12)));
    assert_eq!(action, crate::domain::pull_request::Action::FixChecks.prompt());
    let queued = requests.iter().find_map(|request| match request {
        ArchcarRequest::QueueChatInput {
            thread_id,
            input,
            kind,
            verbatim,
            ..
        } => Some((*thread_id, input.as_str(), kind.clone(), *verbatim)),
        _ => None,
    });
    assert_eq!(
        queued,
        Some((12, PROMPT, ArchcarInputKind::ControlCommand, false))
    );
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::EnsureChatThreadSession { thread_id: 12, .. })),
        1
    );
    assert_eq!(bench.asked(|request| matches!(request, ArchcarRequest::CreateChatThread { .. })), 0);
    assert!(harness.has_text(copy::asked(crate::domain::pull_request::Action::FixChecks)));
    // The chat that got the request is the one the workspace shows next.
    harness.click("pull-request-action");
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::QueueChatInput { thread_id: 12, .. })),
        2
    );
}

#[test]
fn a_workspace_with_no_agent_chat_gets_one_made_for_the_request() {
    let bench = Bench::new()
        .pull_request("open", "passing", counts(12, 0, 0))
        .saying(|said| said.chats = vec![chat(11, "shell")]);
    let mut harness = bench.open();
    harness.click("pull-request-action");
    // The workspace view makes its own first chat ("New chat") when it finds
    // no agent chat; the request still gets one under its own name.
    let made = bench.asked(|request| {
        matches!(request, ArchcarRequest::CreateChatThread { title, .. } if title == copy::GIT_CHAT)
    });
    assert_eq!(made, 1);
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::QueueChatInput { thread_id: 99, .. })),
        1
    );
}

#[test]
fn the_review_button_queues_a_review_prompt() {
    let bench = Bench::new().saying(|said| said.summary.source_branch_ahead = 1);
    let mut harness = bench.open_checks();
    let tree = harness.tree();
    let button = tree.find("review-button").expect("the review button");
    assert_eq!(button.name.as_deref(), Some(copy::REVIEW));
    assert_eq!(button.description.as_deref(), Some(copy::REVIEW_HELP));
    harness.click("review-button");
    let kinds: Vec<ArchcarInputKind> = bench
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::QueueChatInput { kind, .. } => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, [ArchcarInputKind::ReviewPrompt]);
    assert!(harness.has_text(copy::ASKED_REVIEW));
}

#[test]
fn a_request_that_fails_says_so_and_frees_the_button() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ListChatThreads { .. }).then(|| {
            ArchcarResponse::Error {
                message: "no such workspace".to_owned(),
            }
        })
    });
    let mut harness = bench.open();
    harness.click("pull-request-action");
    assert!(harness.has_text(copy::NOT_ASKED));
    let entry = harness.state().screens.workspace.pull_request.entry(WORKSPACE);
    assert_eq!(entry.and_then(|entry| entry.asking), None);
}

fn summaries(bench: &Bench) -> usize {
    bench.asked(|request| matches!(request, ArchcarRequest::GetChecksSummary { .. }))
}

#[test]
fn the_summary_is_read_again_on_a_timer_and_faster_while_something_runs() {
    let bench = Bench::new();
    let mut harness = bench.open();
    let first = summaries(&bench);
    assert_eq!(first, 1);
    harness.advance(30.0);
    assert_eq!(summaries(&bench), first, "idle: not before a minute");
    harness.advance(31.0);
    assert_eq!(summaries(&bench), first + 1);

    bench.say(|said| said.summary.check_status = Some("running".to_owned()));
    harness.advance(61.0);
    let busy = summaries(&bench);
    harness.advance(11.0);
    assert_eq!(summaries(&bench), busy + 1, "busy: every ten seconds");
}

#[test]
fn a_git_change_reads_the_summary_for_the_workspace_on_screen_only() {
    let bench = Bench::new();
    let mut harness = bench.open();
    let before = summaries(&bench);
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: "daemon-logs".to_owned(),
    });
    assert_eq!(summaries(&bench), before);
    bench.say(|said| said.summary.branch_ahead = Some(2));
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert_eq!(summaries(&bench), before + 1);
    let tree = harness.tree();
    let button = tree.find("pull-request-action").expect("the action button");
    assert_eq!(button.name.as_deref(), Some("Push"));
}

#[test]
fn github_is_asked_about_an_open_pull_request_once_a_minute() {
    let bench = Bench::new().pull_request("open", "pending", counts(7, 0, 5));
    let mut harness = bench.open();
    let synced = |bench: &Bench| {
        bench.asked(|request| matches!(request, ArchcarRequest::RefreshPullRequest { .. }))
    };
    harness.advance(1.0);
    assert_eq!(synced(&bench), 1, "at once for a pull request not yet asked about");
    harness.advance(30.0);
    assert_eq!(synced(&bench), 1);
    harness.advance(31.0);
    assert_eq!(synced(&bench), 2);
}

#[test]
fn a_merged_pull_request_is_not_asked_about_again() {
    let bench = Bench::new().pull_request("merged", "passing", counts(12, 0, 0));
    let mut harness = bench.open();
    harness.advance(120.0);
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::RefreshPullRequest { .. })),
        0
    );
}

#[test]
fn a_list_that_cannot_be_read_says_why_and_offers_another_try() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    bench.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ListWorkflowRuns { .. }).then(|| {
            ArchcarResponse::Error {
                message: "gh is not signed in".to_owned(),
            }
        })
    });
    let mut harness = bench.open_checks();
    assert!(harness.has_text(copy::checks::RUNS_NOT_LOADED));
    assert!(harness.has("runs-failed-retry"));
    let before = bench.asked(|request| matches!(request, ArchcarRequest::ListWorkflowRuns { .. }));
    harness.click("runs-failed-retry");
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::ListWorkflowRuns { .. })),
        before + 1
    );
    harness.assert_accessible();
}

#[test]
fn the_commands_open_the_pull_request_and_start_a_review() {
    use crate::commands::CommandId;
    use crate::screens::Screen;
    use crate::screens::workspace::Registration;

    let bench = Bench::new();
    let mut harness = bench.open();
    assert!(!Registration::can_run(harness.state(), CommandId::OpenPullRequest));
    assert!(Registration::can_run(harness.state(), CommandId::StartReview));
    harness.change_with(|app, tx| Registration::run_command(app, CommandId::StartReview, tx));
    assert_eq!(
        bench.asked(|request| matches!(
            request,
            ArchcarRequest::QueueChatInput {
                kind: ArchcarInputKind::ReviewPrompt,
                ..
            }
        )),
        1
    );

    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    let harness = bench.open();
    assert!(Registration::can_run(harness.state(), CommandId::OpenPullRequest));
}

#[test]
fn asking_shows_in_the_button_until_the_request_lands() {
    let bench = Bench::new().pull_request("open", "passing", counts(12, 0, 0));
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let builder = if dark { bench.builder() } else { bench.builder().light() };
        let mut harness = builder.start();
        show_checks(&mut harness);
        harness.change(|app| {
            let state = &mut app.screens.workspace.pull_request;
            state.ensure(WORKSPACE).asking =
                Some(super::Asking::Strip(crate::domain::pull_request::Action::Merge));
        });
        let tree = harness.tree();
        let button = tree.find("pull-request-action").expect("the action button");
        assert_eq!(button.name.as_deref(), Some(copy::ASKING));
        assert!(button.has_state("disabled"));
        let review = tree.find("review-button").expect("the review button");
        assert!(review.has_state("disabled"));
        assert_eq!(review.description.as_deref(), Some(copy::ALREADY_ASKING));
        harness.click("dock-toggle");
        assert!(harness.snapshot(&format!("pull-request-asking-{mode}")).exists());
        harness.assert_accessible();
    }
}

#[test]
fn return_after_the_action_opens_nothing() {
    let bench = Bench::new().pull_request("open", "failing", counts(10, 2, 0));
    let mut harness = bench.open();
    harness.focus("pull-request-action");
    harness.change(|app| {
        let state = &mut app.screens.workspace.pull_request;
        state.ensure(WORKSPACE).asking =
            Some(super::Asking::Strip(crate::domain::pull_request::Action::FixChecks));
    });
    assert_eq!(harness.focused().as_deref(), Some("pull-request-action"));
    harness.press(rune::Key::Enter, rune::Mods::NONE);
    assert_eq!(
        bench.asked(|request| matches!(request, ArchcarRequest::QueueChatInput { .. })),
        0,
        "a second press asks for nothing"
    );
}

#[test]
fn return_after_a_request_went_through_does_not_send_it_again() {
    for button in ["pull-request-action", "review-button"] {
        let bench = Bench::new().pull_request("open", "failing", counts(10, 2, 0));
        let mut harness = bench.open_checks();
        let queued =
            || bench.asked(|request| matches!(request, ArchcarRequest::QueueChatInput { .. }));
        harness.click(button);
        assert_eq!(queued(), 1, "{button}");
        let state = &harness.state().screens.workspace.pull_request;
        assert!(state.entry(WORKSPACE).unwrap().asking.is_none(), "{button}: it went through");
        harness.press(rune::Key::Enter, rune::Mods::NONE);
        harness.press(rune::Key::Enter, rune::Mods::NONE);
        assert_eq!(queued(), 1, "{button}: Return sent it again");
        // Pressing it on purpose still works.
        harness.focus(button);
        harness.press(rune::Key::Text(" ".to_owned()), rune::Mods::NONE);
        assert_eq!(queued(), 2, "{button}: Space");
    }
}
