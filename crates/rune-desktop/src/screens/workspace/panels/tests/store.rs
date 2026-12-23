//! What the fake daemon holds, and the two workspaces the tests start from.

use archductor_core::archcar::protocol::{ArchcarRunScript, ArchcarTimelineEvent};
use archductor_core::workspace::{Checkpoint, Todo};
use archductor_core::workspace_intel::{ContextAttachment, SessionOverlap, Summary, Task};

use crate::domain::ChatId;
use crate::testing::fixtures;

pub const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;
pub const WHEN: &str = "1766400000";
pub const CHAT: ChatId = ChatId(7);
pub const DIFF: &str = "diff --git a/src/retry.rs b/src/retry.rs\n--- a/src/retry.rs\n+++ \
                        b/src/retry.rs\n@@ -1,3 +1,3 @@\n fn retry() {\n-    attempt(1);\n+    \
                        attempt(3);\n }\n";
pub const PROCESSES: &str = "Setups\n#1 exited pid=410 exit=0 started=1766390000 \
                             log=/state/setup-1.log\n\nRuns\n#3 exited pid=4100 exit=1 \
                             started=1766395000 log=/state/run-3.log\n\nChecks\nNo check runs \
                             recorded.\n\nSessions\n#9 claude --resume running pid=77 exit=- \
                             started=1766399000 log=/state/9.log\n";
pub(super) const NO_PROCESSES: &str = "Setups\nNo setup runs recorded.\n\nRuns\nNo runs recorded.\n\nChecks\nNo \
                            check runs recorded.\n\nSessions\nNo sessions recorded.\n";
pub(super) const RUNNING: &str = "#4 running pid=4312 exit=- started=1766400000 log=/state/run-4.log\n";

/// What the fake daemon holds for the one workspace.
pub struct Store {
    pub todos: Vec<Todo>,
    pub checkpoints: Vec<Checkpoint>,
    pub attachments: Vec<ContextAttachment>,
    pub tasks: Vec<Task>,
    pub summary: Option<Summary>,
    pub overlaps: Vec<SessionOverlap>,
    pub timeline: Vec<ArchcarTimelineEvent>,
    pub scripts: Vec<ArchcarRunScript>,
    pub processes: String,
    pub log: String,
    pub spotlight: bool,
    pub diff: String,
    pub truncated: bool,
    pub briefing: String,
    /// Whether a refresh finds something new.
    pub refresh_changes: bool,
    pub(super) next_id: i64,
}

pub fn todo(id: i64, text: &str, status: &str, source: &str) -> Todo {
    Todo {
        id,
        workspace_id: 1,
        text: text.to_owned(),
        status: status.to_owned(),
        source: source.to_owned(),
        created_at: WHEN.to_owned(),
        updated_at: WHEN.to_owned(),
    }
}

pub fn checkpoint(id: i64, message: &str) -> Checkpoint {
    Checkpoint {
        id,
        workspace_id: 1,
        session_id: None,
        git_ref: format!("refs/archductor/checkpoints/{id}"),
        message: message.to_owned(),
        created_at: WHEN.to_owned(),
    }
}

pub fn task(id: i64, title: &str, status: &str) -> Task {
    Task {
        id,
        workspace_id: 1,
        title: title.to_owned(),
        body: String::new(),
        status: status.to_owned(),
        owner_session_id: None,
        owner: None,
        intended_areas: Vec::new(),
        blocked_reason: None,
        review_notes: String::new(),
        linked_session_ids: Vec::new(),
        created_at: WHEN.to_owned(),
        updated_at: WHEN.to_owned(),
    }
}

pub fn attachment(id: i64, kind: &str, body: &str, pinned: bool) -> ContextAttachment {
    ContextAttachment {
        id,
        workspace_id: 1,
        source: "local".to_owned(),
        kind: kind.to_owned(),
        body_or_ref: body.to_owned(),
        scope: String::new(),
        pinned,
        created_at: WHEN.to_owned(),
    }
}

pub fn summary(body: &str, source: &str) -> Summary {
    Summary {
        id: 1,
        workspace_id: 1,
        scope_type: "workspace".to_owned(),
        scope_id: 0,
        body_markdown: body.to_owned(),
        source_refs: vec![source.to_owned()],
        created_at: WHEN.to_owned(),
        updated_at: WHEN.to_owned(),
    }
}

fn event(id: i64, kind: &str, summary: &str) -> ArchcarTimelineEvent {
    ArchcarTimelineEvent {
        id,
        kind: kind.to_owned(),
        summary: summary.to_owned(),
        created_at: WHEN.to_owned(),
    }
}

impl Store {
    /// A workspace nothing has happened in.
    pub fn empty() -> Self {
        Self {
            todos: Vec::new(),
            checkpoints: Vec::new(),
            attachments: Vec::new(),
            tasks: Vec::new(),
            summary: None,
            overlaps: Vec::new(),
            timeline: Vec::new(),
            scripts: Vec::new(),
            processes: NO_PROCESSES.to_owned(),
            log: String::new(),
            spotlight: false,
            diff: String::new(),
            truncated: false,
            briefing: String::new(),
            refresh_changes: false,
            next_id: 100,
        }
    }

    /// A workspace in the middle of its work.
    pub fn busy() -> Self {
        Self {
            todos: vec![
                todo(1, "Cover the timeout path with a test", "open", "user"),
                todo(2, "Ask about the retry budget", "open", "context"),
                todo(3, "Rename the config key", "done", "user"),
            ],
            checkpoints: vec![
                checkpoint(2, "Before the retry rewrite"),
                checkpoint(1, "Tests green"),
            ],
            attachments: vec![
                attachment(1, "note", "Payments must never retry a declined card.", true),
                attachment(2, "file", "docs/retry-policy.md", false),
                ContextAttachment {
                    source: "archivum".to_owned(),
                    ..attachment(3, "memory", "From the memory service", false)
                },
            ],
            tasks: vec![
                Task {
                    owner: Some("Priya".to_owned()),
                    intended_areas: vec!["src/retry".to_owned(), "tests".to_owned()],
                    ..task(1, "Retry failed charges with backoff", "in_progress")
                },
                Task {
                    blocked_reason: Some("Waiting for the sandbox key".to_owned()),
                    ..task(2, "Run against the sandbox", "blocked")
                },
                task(3, "Write the changelog entry", "todo"),
            ],
            summary: Some(summary(
                "## Goal\nRetry failed charges without double-charging.\n\n## Where it stands\nBackoff \
                 is in; the timeout path still needs a test.",
                "archductor:agent",
            )),
            overlaps: vec![SessionOverlap {
                session_id: 9,
                session_title: "Backoff".to_owned(),
                other_session_id: 10,
                other_session_title: "Timeout tests".to_owned(),
                paths: vec!["src/retry.rs".to_owned(), "src/clock.rs".to_owned()],
            }],
            timeline: vec![
                event(1, "workspace.created", "Created from main"),
                event(2, "session.started", "Claude started"),
                event(3, "commit.created", "Add backoff to the retry loop"),
                event(4, "branch.pushed", "Pushed work/payments-retry"),
                event(5, "deploy.started", "Something this build has no name for"),
            ],
            scripts: vec![ArchcarRunScript {
                id: "dev".to_owned(),
                command: "make dev".to_owned(),
                available_in: vec!["workspace".to_owned()],
                default: true,
                icon: None,
                runnable_here: true,
                unavailable_reason: None,
            }],
            processes: PROCESSES.to_owned(),
            log: "\u{1b}[32mready\u{1b}[0m in 412 ms\nlistening on :3000\n".to_owned(),
            diff: DIFF.to_owned(),
            briefing: "## Workspace\n\nGoal.\n\n## Current chat\n\nAsked to cover the timeout path. \
                       Touching src/retry.rs.\n\n## Tasks\n\n- one\n"
                .to_owned(),
            ..Self::empty()
        }
    }
}
