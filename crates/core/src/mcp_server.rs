//! Archductor as an MCP server.
//!
//! The UX strategy asks for MCP/API/CLI near-parity on the real workflow
//! objects — workspaces, tasks, sessions, prompts, summaries, checks, review,
//! PRs, and background work — and explicitly *not* on presentation state. This
//! module maps that set of primitives onto MCP tools.
//!
//! Transport is stdio JSON-RPC, which is what MCP clients spawn. Every tool
//! call becomes an `ArchcarRequest` against the daemon, so the MCP surface can
//! never drift away from what the CLI and the desktop app do — and pointing
//! `ARCHDUCTOR_ARCHCAR_REMOTE` at another machine makes the same tools drive a
//! daemon somewhere else.

use std::io::{BufRead, Write};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::archcar::client::ArchcarClient;
use crate::archcar::protocol::{
    ArchcarRequest, ArchcarResponse, ArchcarWorkspaceSummary, WorkspaceChangeScope,
};

/// MCP protocol revision this server implements.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
pub const SERVER_NAME: &str = "archductor";

/// Names the workspace a tool call belongs to when the caller does not. Set on
/// agent sessions Archductor spawns, so a device-wide MCP registration still
/// lands on the right workspace.
pub const WORKSPACE_ENV: &str = "ARCHDUCTOR_WORKSPACE";
/// Same idea for the chat thread, which only a chat title needs.
pub const THREAD_ENV: &str = "ARCHDUCTOR_THREAD_ID";
/// `1` where an agent runs the commands, `0` in the person's own terminal.
pub const AGENT_ENV: &str = "ARCHDUCTOR_AGENT";

/// How much of the tool surface to expose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum McpProfile {
    /// Everything: the surface an external client or another machine drives.
    #[default]
    Full,
    /// What an agent working inside a workspace needs to keep its own context
    /// current. Deliberately small — every tool costs budget on every turn of
    /// every session, and this server is registered device-wide.
    Session,
    /// An Archductor's session: a full manager of workspaces, chats and their
    /// sessions (see [`ARCHDUCTOR_PROFILE_TOOLS`]). Chosen automatically for a
    /// session that carries
    /// [`crate::archductors::ARCHDUCTOR_ENV`], whatever profile is registered.
    Archductor,
}

impl McpProfile {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "full" => Ok(Self::Full),
            "session" => Ok(Self::Session),
            "archductor" => Ok(Self::Archductor),
            other => anyhow::bail!(
                "unknown MCP profile `{other}` (expected `full`, `session` or `archductor`)"
            ),
        }
    }

    fn includes(self, tool: &ToolSpec) -> bool {
        match self {
            Self::Full => true,
            Self::Session => SESSION_PROFILE_TOOLS.contains(&tool.name),
            Self::Archductor => ARCHDUCTOR_PROFILE_TOOLS.contains(&tool.name),
        }
    }
}

/// What an Archductor's agent can call: it is a full manager. It reads state
/// across workspaces and chats, creates, renames, archives, restores and
/// deletes workspaces, opens, renames, archives and reopens chats, starts and
/// stops their sessions, and sends prompts. These are the same daemon RPCs
/// the CLI and the desktop app use. Pull-request and push tools stay out; the
/// role prompt says to leave those to the person unless asked.
pub const ARCHDUCTOR_PROFILE_TOOLS: [&str; 24] = [
    "list_workspaces",
    "list_repositories",
    "list_sessions",
    "list_attention",
    "read_chat",
    "get_summary",
    "get_context_briefing",
    "list_tasks",
    "my_targets",
    "create_workspace",
    "rename_workspace",
    "archive_workspace",
    "restore_workspace",
    "delete_workspace",
    "create_chat",
    "rename_chat",
    "archive_chat",
    "reopen_chat",
    "start_session",
    "stop_session",
    "interrupt_turn",
    "send_prompt",
    "ask_decision",
    "withdraw_decision",
];

/// The session profile's tool set: name things, keep the handoff summary
/// current, track tasks, and read back what is already known.
///
/// Public because the built-in prompts in [`crate::settings`] name these tools
/// directly, and a test there asserts every tool a prompt cites is one an
/// in-workspace agent can actually see.
pub const SESSION_PROFILE_TOOLS: [&str; 10] = [
    "set_workspace_context",
    "set_chat_context",
    "get_context_briefing",
    "get_summary",
    "list_tasks",
    "create_task",
    "update_task",
    "list_review_comments",
    "add_review_comment",
    "resolve_review_comment",
];

/// How the server was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpOptions {
    pub read_only: bool,
    pub profile: McpProfile,
    /// The credential's access level, enforced per tool call on the request
    /// each call builds. `Full` for stdio servers: their caller already holds
    /// the local socket. The HTTP face sets the bearer token's level.
    pub access: crate::archcar::access::AccessLevel,
}

/// `Full` access by default: an MCP server a user spawns over stdio is gated
/// by the local socket it dials, not by a token.
impl Default for McpOptions {
    fn default() -> Self {
        Self {
            read_only: false,
            profile: McpProfile::default(),
            access: crate::archcar::access::AccessLevel::Full,
        }
    }
}

impl McpOptions {
    pub fn new(read_only: bool, profile: McpProfile) -> Self {
        Self {
            read_only,
            profile,
            ..Self::default()
        }
    }

    pub fn with_access(self, access: crate::archcar::access::AccessLevel) -> Self {
        Self { access, ..self }
    }

    /// The profile a server started inside an agent session should serve.
    /// The device-wide registration says `session`; an Archductor's session is
    /// marked by its environment and gets the Archductor profile instead. A
    /// `full` registration stays full.
    pub fn for_session_environment(self, archductor_id: Option<&str>) -> Self {
        let is_archductor = archductor_id.is_some_and(|id| !id.trim().is_empty());
        if self.profile == McpProfile::Session && is_archductor {
            return Self {
                profile: McpProfile::Archductor,
                ..self
            };
        }
        self
    }
}

/// One MCP tool and the archcar request it turns into.
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema for the tool's arguments.
    pub schema: fn() -> Value,
    /// Whether the tool changes state. Read-only tools stay available when the
    /// server is started with `--read-only`.
    pub mutating: bool,
    pub build: fn(&Value) -> Result<ArchcarRequest>,
}

fn string_arg(args: &Value, key: &str) -> Result<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.trim().is_empty())
        .with_context(|| format!("`{key}` is required"))
}

fn optional_string(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Read a change scope from tool args. A `commit` sha wins over `scope`, since
/// naming a commit is unambiguous about which changes are wanted.
fn scope_arg(args: &Value) -> WorkspaceChangeScope {
    if let Some(sha) = optional_string(args, "commit") {
        return WorkspaceChangeScope::Commit { sha };
    }
    match optional_string(args, "scope").as_deref() {
        Some("uncommitted") => WorkspaceChangeScope::Uncommitted,
        _ => WorkspaceChangeScope::All,
    }
}

fn i64_arg(args: &Value, key: &str) -> Result<i64> {
    args.get(key)
        .and_then(Value::as_i64)
        .with_context(|| format!("`{key}` is required"))
}

fn bool_arg(args: &Value, key: &str, fallback: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn string_list(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
}

fn workspace_schema() -> Value {
    object(json!({"workspace": {"type": "string"}}), &["workspace"])
}

fn empty_schema() -> Value {
    object(json!({}), &[])
}

/// The tool surface. Workflow objects only — no panel splits, selected tabs, or
/// scroll positions, per the strategy's explicit non-goal.
pub fn tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "list_workspaces",
            description: "List every workspace (branch) with status, agent, change, and PR counts.",
            schema: empty_schema,
            mutating: false,
            build: |_| Ok(ArchcarRequest::ListWorkspaces),
        },
        ToolSpec {
            name: "list_repositories",
            description: "List registered repositories (projects) and their workspace counts.",
            schema: empty_schema,
            mutating: false,
            build: |_| Ok(ArchcarRequest::ListRepositories),
        },
        ToolSpec {
            name: "create_workspace",
            description: "Create a workspace (branch + worktree) in a repository.",
            schema: || {
                object(
                    json!({
                        "repository": {"type": "string"},
                        "name": {"type": "string"},
                        "branch": {"type": "string"},
                        "base_ref": {"type": "string"},
                    }),
                    &["repository", "name", "branch"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::CreateWorkspace {
                    repository: string_arg(args, "repository")?,
                    name: string_arg(args, "name")?,
                    branch: string_arg(args, "branch")?,
                    base_ref: optional_string(args, "base_ref"),
                })
            },
        },
        ToolSpec {
            name: "archive_workspace",
            description: "Archive a workspace: hide it from the active list. Its worktree, \
                          branch, and chats stay on disk; restore brings it back.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                    }),
                    &["workspace"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::ArchiveWorkspace {
                    workspace: string_arg(args, "workspace")?,
                    remove_worktree: false,
                })
            },
        },
        ToolSpec {
            name: "restore_workspace",
            description: "Bring an archived workspace back into the active list.",
            schema: workspace_schema,
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::RestoreWorkspace {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "rename_workspace",
            description: "Rename a workspace (its display name; the branch keeps its name).",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "new_name": {"type": "string"},
                    }),
                    &["workspace", "new_name"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::RenameWorkspace {
                    workspace: string_arg(args, "workspace")?,
                    new_name: string_arg(args, "new_name")?,
                })
            },
        },
        ToolSpec {
            name: "delete_workspace",
            description: "Delete a workspace record. Like `archductor workspace delete`, it \
                          removes the worktree (uncommitted changes included) and deletes the \
                          local branch unless `keep_worktree` / `keep_branch` is set.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "keep_worktree": {"type": "boolean"},
                        "keep_branch": {"type": "boolean"},
                    }),
                    &["workspace"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::DeleteWorkspace {
                    workspace: string_arg(args, "workspace")?,
                    remove_worktree: !bool_arg(args, "keep_worktree", false),
                    delete_branch: !bool_arg(args, "keep_branch", false),
                })
            },
        },
        ToolSpec {
            name: "create_chat",
            description: "Open a new chat in a workspace under a provider (claude, codex, or \
                          any managed provider). It starts its agent on the first prompt.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "provider": {"type": "string"},
                        "title": {"type": "string"},
                    }),
                    &["workspace", "provider"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::CreateChatThread {
                    workspace: string_arg(args, "workspace")?,
                    provider: string_arg(args, "provider")?,
                    title: optional_string(args, "title").unwrap_or_else(|| "New chat".to_owned()),
                })
            },
        },
        ToolSpec {
            name: "rename_chat",
            description: "Rename a chat in a workspace.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "thread_id": {"type": "integer"},
                        "title": {"type": "string"},
                    }),
                    &["workspace", "thread_id", "title"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::ApplyAgentContext {
                    workspace: string_arg(args, "workspace")?,
                    thread_id: Some(i64_arg(args, "thread_id")?),
                    workspace_name: None,
                    branch_name: None,
                    chat_title: Some(string_arg(args, "title")?),
                    summary: None,
                    chat_summary: None,
                })
            },
        },
        ToolSpec {
            name: "archive_chat",
            description: "Close (archive) a chat: it leaves the workspace's chat strip and can \
                          be reopened. Archductor has no permanent chat delete; this is it. \
                          Stop its session first if one is running.",
            schema: || object(json!({"thread_id": {"type": "integer"}}), &["thread_id"]),
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::CloseChatThread {
                    thread_id: i64_arg(args, "thread_id")?,
                })
            },
        },
        ToolSpec {
            name: "reopen_chat",
            description: "Reopen an archived chat.",
            schema: || object(json!({"thread_id": {"type": "integer"}}), &["thread_id"]),
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::ReopenChatThread {
                    thread_id: i64_arg(args, "thread_id")?,
                })
            },
        },
        ToolSpec {
            name: "start_session",
            description: "Start (or reuse) the agent session for a chat. `provider` must be \
                          the chat's provider.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "thread_id": {"type": "integer"},
                        "provider": {"type": "string"},
                    }),
                    &["workspace", "thread_id", "provider"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::EnsureChatThreadSession {
                    workspace: string_arg(args, "workspace")?,
                    thread_id: i64_arg(args, "thread_id")?,
                    kind: crate::workspace::SessionKind::new(&string_arg(args, "provider")?),
                    harness: None,
                })
            },
        },
        ToolSpec {
            name: "stop_session",
            description: "Stop an agent session and its process tree. Pass the chat's \
                          `thread_id` (its live session is looked up) or a `session_id`.",
            schema: || {
                object(
                    json!({
                        "thread_id": {"type": "integer"},
                        "session_id": {"type": "integer"},
                    }),
                    &[],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::KillSession {
                    session_id: i64_arg(args, "session_id")?,
                })
            },
        },
        ToolSpec {
            name: "interrupt_turn",
            description: "Cancel the turn a chat's session is running without ending the \
                          session. Pass the chat's `thread_id` or a `session_id`.",
            schema: || {
                object(
                    json!({
                        "thread_id": {"type": "integer"},
                        "session_id": {"type": "integer"},
                    }),
                    &[],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::InterruptTurn {
                    session_id: i64_arg(args, "session_id")?,
                })
            },
        },
        ToolSpec {
            name: "list_tasks",
            description: "List the tasks in a workspace: what each agent is meant to be doing.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListTasks {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "create_task",
            description: "Create a task in a workspace, optionally with the files it should touch.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "title": {"type": "string"},
                        "body": {"type": "string"},
                        "intended_areas": {"type": "array", "items": {"type": "string"}},
                    }),
                    &["workspace", "title"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::CreateTask {
                    workspace: string_arg(args, "workspace")?,
                    title: string_arg(args, "title")?,
                    body: optional_string(args, "body").unwrap_or_default(),
                    intended_areas: string_list(args, "intended_areas"),
                })
            },
        },
        ToolSpec {
            name: "update_task",
            description:
                "Update a task's status (todo, in_progress, blocked, review, done), title, body, human owner, blocked reason, or review notes.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "task_id": {"type": "integer"},
                        "status": {"type": "string", "enum": ["todo", "in_progress", "blocked", "review", "done"]},
                        "title": {"type": "string"},
                        "body": {"type": "string"},
                        "owner": {"type": "string"},
                        "blocked_reason": {"type": "string"},
                        "review_notes": {"type": "string"},
                    }),
                    &["workspace", "task_id"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::UpdateTask {
                    workspace: string_arg(args, "workspace")?,
                    task_id: i64_arg(args, "task_id")?,
                    update: crate::workspace_intel::TaskUpdate {
                        title: optional_string(args, "title"),
                        body: optional_string(args, "body"),
                        status: optional_string(args, "status"),
                        owner: optional_string(args, "owner").map(Some),
                        blocked_reason: optional_string(args, "blocked_reason").map(Some),
                        review_notes: optional_string(args, "review_notes"),
                        ..Default::default()
                    },
                })
            },
        },
        ToolSpec {
            name: "list_review_comments",
            description:
                "List the open review comments on a workspace's changes: file, lines and text.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListReviewComments {
                    workspace: string_arg(args, "workspace")?,
                    for_agent: true,
                })
            },
        },
        ToolSpec {
            name: "add_review_comment",
            description:
                "Leave a review comment on a changed file, for the person to see beside its diff. Give the line, or the first and last line, as the file is now; leave both out to comment on the whole file.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "file_path": {"type": "string", "description": "Path from the workspace root."},
                        "line_number": {"type": "integer"},
                        "end_line": {"type": "integer"},
                        "body": {"type": "string"},
                    }),
                    &["workspace", "file_path", "body"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::AddReviewComment {
                    workspace: string_arg(args, "workspace")?,
                    file_path: string_arg(args, "file_path")?,
                    line_number: args.get("line_number").and_then(Value::as_i64),
                    end_line: args.get("end_line").and_then(Value::as_i64),
                    body: string_arg(args, "body")?,
                })
            },
        },
        ToolSpec {
            name: "resolve_review_comment",
            description:
                "Mark a review comment as resolved, once what it asks for is done or answered.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "comment_id": {"type": "integer"},
                    }),
                    &["workspace", "comment_id"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::ResolveReviewComment {
                    workspace: string_arg(args, "workspace")?,
                    comment_id: i64_arg(args, "comment_id")?,
                })
            },
        },
        ToolSpec {
            name: "list_sessions",
            description: "List the agent sessions (chat threads) in a workspace.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListChatThreads {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "session_contributions",
            description:
                "Per-agent diff contributions: which session touched which files, and whether those changes survive in the branch.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListSessionContributions {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "session_runs",
            description:
                "The commands, checks, and runs the daemon executed for one agent session — its run history.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "session_id": {"type": "integer"},
                    }),
                    &["workspace", "session_id"],
                )
            },
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListSessionRuns {
                    workspace: string_arg(args, "workspace")?,
                    session_id: i64_arg(args, "session_id")?,
                })
            },
        },
        ToolSpec {
            name: "snapshot_diff_contribution",
            description:
                "Persist a durable snapshot of one session's diff contribution: files, patch, commands, plus supplied risks/blockers.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "session_id": {"type": "integer"},
                        "risks": {"type": "array", "items": {"type": "string"}},
                        "blockers": {"type": "array", "items": {"type": "string"}},
                    }),
                    &["workspace", "session_id"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::SnapshotDiffContribution {
                    workspace: string_arg(args, "workspace")?,
                    session_id: i64_arg(args, "session_id")?,
                    risks: string_list(args, "risks"),
                    blockers: string_list(args, "blockers"),
                })
            },
        },
        ToolSpec {
            name: "diff_contributions",
            description: "The stored per-session diff contribution snapshots for a workspace.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListDiffContributions {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "list_attention",
            description: "The ranked list of what needs a human across every workspace: \
                          agents asking questions, failed or stalled sessions, finished \
                          tasks, failing checks, open pull requests, idle agents.",
            schema: empty_schema,
            mutating: false,
            build: |_| Ok(ArchcarRequest::ListAttention {}),
        },
        ToolSpec {
            name: "read_chat",
            description: "Read a chat's conversation (user and agent messages, no tool \
                          calls) by its thread id.",
            schema: || object(json!({"thread_id": {"type": "integer"}}), &["thread_id"]),
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetChatTranscript {
                    thread_id: i64_arg(args, "thread_id")?,
                })
            },
        },
        ToolSpec {
            name: "my_targets",
            description: "This Archductor's name, the workspaces and chats it monitors, \
                          whether its watch updates are paused, and the decisions it still \
                          waits for.",
            schema: || object(json!({"archductor_id": {"type": "integer"}}), &[]),
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetArchductor {
                    id: i64_arg(args, "archductor_id")?,
                })
            },
        },
        ToolSpec {
            name: "ask_decision",
            description: "Put a decision before the person, on a card that stays until it is \
                          settled. Does not wait: the reply arrives in this Archductor's chat \
                          as a message from the person. Ask one question, and give the choices \
                          as `options` when there are clear ones; the person can always answer \
                          in their own words.",
            schema: || {
                object(
                    json!({
                        "archductor_id": {"type": "integer"},
                        "question": {"type": "string", "description": "One line, at most 300 characters."},
                        "detail": {"type": "string", "description": "What the person needs to know to decide. Plain text, short."},
                        "options": {"type": "array", "items": {"type": "string"}, "description": "At most 6 short answers."},
                    }),
                    &["question"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::AskDecision {
                    archductor_id: i64_arg(args, "archductor_id")?,
                    question: string_arg(args, "question")?,
                    detail: optional_string(args, "detail"),
                    options: string_list(args, "options"),
                })
            },
        },
        ToolSpec {
            name: "withdraw_decision",
            description: "Take back a decision this Archductor asked for, when it no longer \
                          matters. `my_targets` lists the open ones.",
            schema: || {
                object(
                    json!({
                        "archductor_id": {"type": "integer"},
                        "decision_id": {"type": "integer"},
                    }),
                    &["decision_id"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::WithdrawDecision {
                    archductor_id: i64_arg(args, "archductor_id")?,
                    decision_id: i64_arg(args, "decision_id")?,
                })
            },
        },
        ToolSpec {
            name: "send_prompt",
            description: "Queue a prompt for an agent session in a workspace. `session_kind` \
                          must match the chat's provider (defaults to codex).",
            schema: || {
                object(
                    json!({
                        "thread_id": {"type": "integer"},
                        "prompt": {"type": "string"},
                        "session_kind": {"type": "string", "description": "The chat's provider: codex, claude, or any managed provider key."},
                    }),
                    &["thread_id", "prompt"],
                )
            },
            mutating: true,
            build: |args| {
                let prompt = string_arg(args, "prompt")?;
                Ok(ArchcarRequest::QueueChatInput {
                    thread_id: i64_arg(args, "thread_id")?,
                    input: prompt.clone(),
                    visible_input: Some(prompt),
                    kind: crate::archcar::protocol::ArchcarInputKind::User,
                    session_kind: match optional_string(args, "session_kind") {
                        Some(kind) if !kind.trim().is_empty() => {
                            crate::workspace::SessionKind::new(kind.trim())
                        }
                        _ => crate::workspace::SessionKind::CODEX,
                    },
                    verbatim: false,
                    from_agent: true,
                })
            },
        },
        ToolSpec {
            name: "get_summary",
            description: "Read the stored operational summaries for a workspace.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListSummaries {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "draft_summary",
            description:
                "Draft (without storing) the workspace summary, or a session handoff summary when session_id is given.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "session_id": {"type": "integer"},
                    }),
                    &["workspace"],
                )
            },
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::DraftSummary {
                    workspace: string_arg(args, "workspace")?,
                    session_id: args.get("session_id").and_then(Value::as_i64),
                })
            },
        },
        ToolSpec {
            name: "save_summary",
            description: "Store a summary for a workspace, session, task, review, or handoff scope.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "scope_type": {"type": "string", "enum": ["workspace", "session", "task", "review", "handoff"]},
                        "scope_id": {"type": "integer"},
                        "body_markdown": {"type": "string"},
                    }),
                    &["workspace", "body_markdown"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::SaveSummary {
                    workspace: string_arg(args, "workspace")?,
                    scope_type: optional_string(args, "scope_type")
                        .unwrap_or_else(|| "workspace".to_owned()),
                    scope_id: args.get("scope_id").and_then(Value::as_i64),
                    body_markdown: string_arg(args, "body_markdown")?,
                    source_refs: string_list(args, "source_refs"),
                })
            },
        },
        ToolSpec {
            name: "set_workspace_context",
            description:
                "Set this workspace's durable context: a short summary for whoever works here next, \
                 and real names for the workspace, branch, and chat while they are still \
                 placeholders. The summary covers the whole workspace — every change on the \
                 branch, whichever chat made it; use `set_chat_context` for what one chat is \
                 doing. Call it when you learn what the task actually is, and again when the \
                 state of the work changes. The summary replaces the stored one, so write it \
                 whole: goal, where the work stands, decisions made, what is next, open questions. \
                 Leave out file lists, session lists, and check status — Archductor shows those in \
                 its own tabs. Workspace and branch names are accepted once per workspace.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "thread_id": {"type": "integer"},
                        "summary": {"type": "string", "description": "At most 150 words of prose for the next agent."},
                        "workspace_name": {"type": "string", "description": "2-4 words naming the task, lowercase."},
                        "branch_name": {"type": "string", "description": "kebab-case slug of the task, no prefix."},
                        "chat_title": {"type": "string", "description": "At most 48 characters, title case."},
                    }),
                    &[],
                )
            },
            mutating: true,
            build: |args| {
                let request = ArchcarRequest::ApplyAgentContext {
                    workspace: string_arg(args, "workspace")?,
                    thread_id: args.get("thread_id").and_then(Value::as_i64),
                    workspace_name: optional_string(args, "workspace_name"),
                    branch_name: optional_string(args, "branch_name"),
                    chat_title: optional_string(args, "chat_title"),
                    summary: optional_string(args, "summary"),
                    chat_summary: None,
                };
                if let ArchcarRequest::ApplyAgentContext {
                    workspace_name: None,
                    branch_name: None,
                    chat_title: None,
                    summary: None,
                    ..
                } = &request
                {
                    anyhow::bail!(
                        "set_workspace_context needs at least one of `summary`, \
                         `workspace_name`, `branch_name`, or `chat_title`"
                    );
                }
                Ok(request)
            },
        },
        ToolSpec {
            name: "set_chat_context",
            description:
                "Set this chat's durable context: a short summary of what was asked in this chat, \
                 the tasks it owns, and where each one stands, plus a real chat title while it is \
                 still a placeholder. The workspace summary (`set_workspace_context`) covers the \
                 whole branch; this one covers only the current chat. Call it when a task in this \
                 chat starts, finishes, or changes direction. The summary replaces the stored one, \
                 so write it whole. Leave out file lists and check status.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "thread_id": {"type": "integer"},
                        "summary": {"type": "string", "description": "At most 150 words of prose about this chat's tasks."},
                        "chat_title": {"type": "string", "description": "At most 48 characters, title case."},
                    }),
                    &[],
                )
            },
            mutating: true,
            build: |args| {
                let thread_id = args.get("thread_id").and_then(Value::as_i64).context(
                    "set_chat_context needs `thread_id`; it is filled in automatically inside \
                     an Archductor session",
                )?;
                let chat_summary = optional_string(args, "summary");
                let chat_title = optional_string(args, "chat_title");
                anyhow::ensure!(
                    chat_summary.is_some() || chat_title.is_some(),
                    "set_chat_context needs at least one of `summary` or `chat_title`"
                );
                Ok(ArchcarRequest::ApplyAgentContext {
                    workspace: string_arg(args, "workspace")?,
                    thread_id: Some(thread_id),
                    workspace_name: None,
                    branch_name: None,
                    chat_title,
                    summary: None,
                    chat_summary,
                })
            },
        },
        ToolSpec {
            name: "refresh_summary",
            description:
                "Refresh and store the operational summary for a workspace, session/current chat, or task from branch-local evidence.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "scope_type": {"type": "string", "enum": ["workspace", "session", "current_chat", "task"]},
                        "scope_id": {"type": "integer"},
                    }),
                    &["workspace"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::RefreshSummary {
                    workspace: string_arg(args, "workspace")?,
                    scope_type: optional_string(args, "scope_type")
                        .unwrap_or_else(|| "workspace".to_owned()),
                    scope_id: args.get("scope_id").and_then(Value::as_i64),
                })
            },
        },
        ToolSpec {
            name: "get_context_briefing",
            description:
                "Read the current AI context briefing for a workspace and optional current chat thread: workspace summary, current chat, tasks, next actions.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "thread_id": {"type": "integer"},
                    }),
                    &["workspace"],
                )
            },
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetContextBriefing {
                    workspace: string_arg(args, "workspace")?,
                    thread_id: args.get("thread_id").and_then(Value::as_i64),
                })
            },
        },
        ToolSpec {
            name: "sync_chat_tasks",
            description:
                "Create or update native workspace tasks from clear action items in the current chat.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "thread_id": {"type": "integer"},
                    }),
                    &["workspace"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::SyncChatTasks {
                    workspace: string_arg(args, "workspace")?,
                    thread_id: args.get("thread_id").and_then(Value::as_i64),
                })
            },
        },
        ToolSpec {
            name: "add_context",
            description: "Pin a branch-local note or file as context for this workspace.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "body_or_ref": {"type": "string"},
                        "kind": {"type": "string", "enum": ["note", "summary", "context_pack", "file", "memory"]},
                        "pinned": {"type": "boolean"},
                    }),
                    &["workspace", "body_or_ref"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::AddContextAttachment {
                    workspace: string_arg(args, "workspace")?,
                    source: "local".to_owned(),
                    kind: optional_string(args, "kind").unwrap_or_else(|| "note".to_owned()),
                    body_or_ref: string_arg(args, "body_or_ref")?,
                    scope: optional_string(args, "scope").unwrap_or_default(),
                    pinned: bool_arg(args, "pinned", false),
                })
            },
        },
        ToolSpec {
            name: "list_context",
            description: "List the branch-local context attachments for a workspace.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListContextAttachments {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "get_changes",
            description:
                "List the changed files in a workspace, against the review base by default.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "scope": {"type": "string", "enum": ["all", "uncommitted"]},
                        "commit": {"type": "string", "description": "Limit to one commit's changes."},
                    }),
                    &["workspace"],
                )
            },
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetWorkspaceChanges {
                    workspace: string_arg(args, "workspace")?,
                    scope: scope_arg(args),
                })
            },
        },
        ToolSpec {
            name: "get_diff",
            description: "Print the unified diff for a workspace, or for one file in it.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "path": {"type": "string"},
                        "scope": {"type": "string", "enum": ["all", "uncommitted"]},
                        "commit": {"type": "string", "description": "Limit to one commit's changes."},
                        "ignore_whitespace": {"type": "boolean", "description": "Leave out changes that are only in spaces and tabs."},
                    }),
                    &["workspace"],
                )
            },
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetWorkspaceDiff {
                    workspace: string_arg(args, "workspace")?,
                    path: optional_string(args, "path"),
                    scope: scope_arg(args),
                    ignore_whitespace: bool_arg(args, "ignore_whitespace", false),
                })
            },
        },
        ToolSpec {
            name: "list_checks",
            description: "List the repository's configured checks for a workspace.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListWorkspaceChecks {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "run_check",
            description: "Run one configured check in a workspace by key.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "key": {"type": "string"},
                    }),
                    &["workspace", "key"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::RunWorkspaceCheck {
                    workspace: string_arg(args, "workspace")?,
                    key: string_arg(args, "key")?,
                })
            },
        },
        ToolSpec {
            name: "get_review_status",
            description: "Merge-readiness summary: changes, checks, todos, review comments, PR state.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetChecksSummary {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "draft_pull_request",
            description:
                "Generate a PR title and body from the workspace summary, tasks, agent contributions, checks, and risks.",
            schema: workspace_schema,
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::GetPullRequestDraft {
                    workspace: string_arg(args, "workspace")?,
                })
            },
        },
        ToolSpec {
            name: "create_pull_request",
            description: "Open a GitHub pull request for a workspace using local gh auth.",
            schema: || {
                object(
                    json!({
                        "workspace": {"type": "string"},
                        "title": {"type": "string"},
                        "body": {"type": "string"},
                        "draft": {"type": "boolean"},
                    }),
                    &["workspace"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::CreatePullRequest {
                    workspace: string_arg(args, "workspace")?,
                    title: optional_string(args, "title"),
                    body: optional_string(args, "body"),
                    draft: bool_arg(args, "draft", true),
                })
            },
        },
        ToolSpec {
            name: "start_background_task",
            description:
                "Create a workspace, run an agent on a prompt in the background, then prepare the review (checks, summary, optional PR).",
            schema: || {
                object(
                    json!({
                        "repository": {"type": "string"},
                        "prompt": {"type": "string"},
                        "title": {"type": "string"},
                        "provider": {"type": "string", "enum": ["codex", "claude"]},
                        "model": {"type": "string"},
                        "run_checks": {"type": "boolean"},
                        "open_pr": {"type": "boolean"},
                        "draft_pr": {"type": "boolean"},
                        "extra_agents": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "provider": {"type": "string", "enum": ["codex", "claude"]},
                                    "prompt": {"type": "string"},
                                },
                                "required": ["provider"],
                            },
                        },
                    }),
                    &["repository", "prompt"],
                )
            },
            mutating: true,
            build: |args| {
                Ok(ArchcarRequest::StartBackgroundTask {
                    input: crate::background_tasks::StartBackgroundTask {
                        repository: string_arg(args, "repository")?,
                        prompt: string_arg(args, "prompt")?,
                        title: optional_string(args, "title"),
                        workspace_name: optional_string(args, "workspace_name"),
                        branch: optional_string(args, "branch"),
                        base_ref: optional_string(args, "base_ref"),
                        provider: optional_string(args, "provider")
                            .unwrap_or_else(|| "codex".to_owned()),
                        model: optional_string(args, "model"),
                        run_checks: bool_arg(args, "run_checks", true),
                        open_pr: bool_arg(args, "open_pr", false),
                        draft_pr: bool_arg(args, "draft_pr", true),
                        extra_agents: args
                            .get("extra_agents")
                            .and_then(|value| value.as_array())
                            .map(|specs| {
                                specs
                                    .iter()
                                    .filter_map(|spec| {
                                        let provider = spec.get("provider")?.as_str()?.to_owned();
                                        Some(crate::background_tasks::BackgroundAgentSpec {
                                            provider,
                                            prompt: spec
                                                .get("prompt")
                                                .and_then(|value| value.as_str())
                                                .map(str::to_owned),
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    },
                })
            },
        },
        ToolSpec {
            name: "list_background_tasks",
            description: "List background development tasks and their progress.",
            schema: || object(json!({"active_only": {"type": "boolean"}}), &[]),
            mutating: false,
            build: |args| {
                Ok(ArchcarRequest::ListBackgroundTasks {
                    active_only: bool_arg(args, "active_only", false),
                })
            },
        },
    ]
}

pub fn tool_definitions(options: McpOptions) -> Vec<Value> {
    tools()
        .into_iter()
        .filter(|tool| options.profile.includes(tool))
        .filter(|tool| !options.read_only || !tool.mutating)
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": (tool.schema)(),
            })
        })
        .collect()
}

/// Which workspace a call belongs to when the caller did not say, plus every
/// workspace name the daemon knows. Archductor registers one MCP server for the
/// whole device, so the agent should not have to know a workspace name it never
/// chose — the session's environment or the directory it is working in answers
/// for it.
///
/// The names come back with it because the guard below needs them: deciding
/// whether a caller-supplied name is a *different* workspace takes the list,
/// and asking for it twice would be a second round trip.
#[derive(Default)]
struct SessionWorkspaceScope {
    session: Option<String>,
    /// `None` when the daemon did not answer, which is not the same as "no
    /// workspaces" — the guard refuses rather than guesses.
    known: Option<Vec<String>>,
}

fn session_workspace_scope(client: &ArchcarClient) -> SessionWorkspaceScope {
    let env_name = std::env::var(WORKSPACE_ENV)
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let Some(ArchcarResponse::Workspaces { workspaces }) =
        client.send(ArchcarRequest::ListWorkspaces).ok()
    else {
        // The daemon could not answer, so the environment's word stands.
        return SessionWorkspaceScope {
            session: env_name,
            known: None,
        };
    };
    SessionWorkspaceScope {
        session: resolve_default_workspace(env_name, &workspaces, std::env::current_dir().ok()),
        known: Some(
            workspaces
                .iter()
                .map(|workspace| workspace.name.clone())
                .collect(),
        ),
    }
}

/// Whether a caller-supplied workspace name is this session's own.
///
/// The session was told its workspace's name when it spawned, and
/// `set_workspace_context` can rename the workspace mid-session, so the name
/// the agent has in hand is routinely one rename out of date. Refusing it
/// taught nothing — the workspace is the session's either way, and the agent
/// has no way to learn the new name from the refusal. A supplied name is only
/// another workspace when the daemon still has a workspace by that name; when
/// the daemon did not answer we cannot tell, so the exact match is all that
/// passes.
fn supplied_is_session_workspace(supplied: &str, session: &str, known: Option<&[String]>) -> bool {
    if supplied == session {
        return true;
    }
    known.is_some_and(|known| !known.iter().any(|name| name == supplied))
}

fn resolve_default_workspace(
    env_name: Option<String>,
    workspaces: &[ArchcarWorkspaceSummary],
    cwd: Option<std::path::PathBuf>,
) -> Option<String> {
    // The environment names the workspace as it was when the session spawned.
    // A rename since then leaves that name pointing at nothing, and every call
    // bound to it fails at the daemon. The workspace directory does not move on
    // rename, so when the name is gone fall through to matching by path.
    if let Some(name) = &env_name {
        if workspaces.iter().any(|workspace| &workspace.name == name) {
            return env_name;
        }
    }
    let cwd = cwd?;
    // Both sides are canonicalized: on macOS `/tmp` is a symlink, so a stored
    // workspace path and the agent's cwd routinely disagree about the same
    // directory. Longest matching root wins, so a nested workspace beats its
    // parent.
    let cwd = std::fs::canonicalize(&cwd).unwrap_or(cwd);
    workspaces
        .iter()
        .filter(|workspace| {
            let path = std::path::PathBuf::from(&workspace.path);
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            cwd.starts_with(&path)
        })
        .max_by_key(|workspace| workspace.path.len())
        .map(|workspace| workspace.name.clone())
}

fn default_thread_id() -> Option<i64> {
    std::env::var(THREAD_ENV).ok()?.trim().parse().ok()
}

/// Bind a call to the session it came from.
///
/// The session profile is registered device-wide and injected into every agent
/// session, so without this an agent could name any workspace it liked and
/// rename it, overwrite its summary, or retitle a chat in it. Under that profile
/// the session's own workspace and thread win, and a call naming a different one
/// is refused rather than silently redirected — the model should learn that the
/// argument is not its to choose.
///
/// The full profile keeps caller-supplied identities: it is the surface an
/// external client (or another machine) drives across every workspace. Both
/// profiles fill in what the caller omitted.
/// The live session running a chat, the way the CLI finds it: the chat
/// snapshot is the one request that maps a thread to its session.
fn live_session_for_thread(client: &ArchcarClient, thread_id: i64) -> Result<i64> {
    match client.send(ArchcarRequest::GetChatSnapshot {
        thread_id,
        include_provider_events: Some(false),
    })? {
        ArchcarResponse::ChatSnapshot { snapshot } => snapshot
            .live_session
            .map(|live| live.session_id)
            .with_context(|| format!("chat {thread_id} has no running session")),
        ArchcarResponse::Error { message } => anyhow::bail!("{message}"),
        other => anyhow::bail!(
            "unexpected response reading chat {thread_id}: {}",
            crate::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

fn bind_session_arguments(
    client: &ArchcarClient,
    tool: &ToolSpec,
    args: &Value,
    profile: McpProfile,
) -> Result<Value> {
    let schema = (tool.schema)();
    let accepts = |key: &str| {
        schema
            .get("properties")
            .and_then(|properties| properties.get(key))
            .is_some()
    };
    let mut args = args.clone();
    let Some(object) = args.as_object_mut() else {
        return Ok(args);
    };

    // Session tools take a chat's thread id as well as a session id: chats
    // are what every listing names, and only the daemon knows which session
    // runs one right now.
    if accepts("session_id") && accepts("thread_id") && object.get("session_id").is_none() {
        if let Some(thread_id) = object.get("thread_id").and_then(Value::as_i64) {
            let session_id = live_session_for_thread(client, thread_id)?;
            object.insert("session_id".to_owned(), Value::from(session_id));
        }
    }

    // An Archductor acts on other chats and workspaces, so its own (the
    // hidden home and its own thread) are never filled in for it. Only its
    // own id is, for `my_targets`.
    if profile == McpProfile::Archductor {
        if accepts("archductor_id") && object.get("archductor_id").is_none() {
            if let Some(id) = crate::archductors::acting_archductor() {
                object.insert("archductor_id".to_owned(), Value::from(id));
            }
        }
        return Ok(args);
    }

    if accepts("workspace") {
        let supplied = optional_string(&Value::Object(object.clone()), "workspace");
        // Resolving costs a round trip when the environment does not answer, so
        // only ask when the value is actually going to be used.
        let scope = if profile == McpProfile::Session || supplied.is_none() {
            session_workspace_scope(client)
        } else {
            SessionWorkspaceScope::default()
        };
        let known = scope.known;
        if let Some(session) = scope.session {
            if profile == McpProfile::Session {
                if let Some(supplied) = supplied.as_deref() {
                    anyhow::ensure!(
                        supplied_is_session_workspace(supplied, &session, known.as_deref()),
                        "this session belongs to workspace `{session}`, so it cannot act on \
                         `{supplied}`"
                    );
                }
                object.insert("workspace".to_owned(), Value::String(session));
            } else if supplied.is_none() {
                object.insert("workspace".to_owned(), Value::String(session));
            }
        }
    }

    if accepts("thread_id") {
        let supplied = object.get("thread_id").and_then(Value::as_i64);
        if let Some(session) = default_thread_id() {
            if profile == McpProfile::Session {
                if let Some(supplied) = supplied {
                    anyhow::ensure!(
                        supplied == session,
                        "this session is chat {session}, so it cannot act on chat {supplied}"
                    );
                }
                object.insert("thread_id".to_owned(), Value::from(session));
            } else if supplied.is_none() {
                object.insert("thread_id".to_owned(), Value::from(session));
            }
        }
    }

    Ok(args)
}

/// Run one tool by name and return its archcar response as JSON.
pub fn call_tool(
    client: &ArchcarClient,
    name: &str,
    args: &Value,
    options: McpOptions,
) -> Result<Value> {
    let tools = tools();
    let tool = tools
        .iter()
        .find(|tool| tool.name == name)
        .with_context(|| format!("unknown tool `{name}`"))?;
    anyhow::ensure!(
        options.profile.includes(tool),
        "`{name}` is not available in this server's tool profile"
    );
    anyhow::ensure!(
        !options.read_only || !tool.mutating,
        "`{name}` changes state and this server is running read-only"
    );
    let args = bind_session_arguments(client, tool, args, options.profile)?;
    let request = (tool.build)(&args)?;
    // The bearer's level, enforced on the request this call actually builds —
    // the same classification the daemon applies to its own transports. This
    // matters because this bridge dials the daemon's local socket, which is
    // `full`.
    let needed = crate::archcar::access::required_access(&request);
    anyhow::ensure!(
        options.access.allows(needed),
        "`{name}` needs access level `{needed}` and this connection's token is `{}`",
        options.access
    );
    let response = client.send(request)?;
    if let ArchcarResponse::Error { message } = &response {
        anyhow::bail!("{message}");
    }
    // The bridge dials the local socket (full); the bearer's reply is
    // rebuilt to the guest shapes just like the daemon's own transports.
    let response = crate::archcar::guest::guest_response(response, options.access);
    Ok(serde_json::to_value(response)?)
}

/// Serve MCP over stdio until the client closes the stream.
pub fn serve_stdio(client: &ArchcarClient, options: McpOptions) -> Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut line = String::new();
    let mut reader = stdin.lock();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line.trim().is_empty() {
            continue;
        }
        let Some(response) = handle_message(client, &line, options) else {
            // Notifications get no reply, per JSON-RPC.
            continue;
        };
        writeln!(stdout, "{response}")?;
        stdout.flush()?;
    }
}

/// Handle one JSON-RPC message. Returns `None` for notifications.
pub fn handle_message(client: &ArchcarClient, line: &str, options: McpOptions) -> Option<String> {
    // Whoever calls a tool is an agent, whatever its environment says.
    let client = &client.clone().from_agent(true);
    let message: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(err) => {
            return Some(error_response(
                Value::Null,
                -32700,
                &format!("parse error: {err}"),
            ));
        }
    };
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    // No id means a notification: act, but stay silent.
    let id = id?;

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_definitions(options)})),
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(client, &name, &args, options) {
                Ok(value) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&value).unwrap_or_default(),
                    }],
                    "isError": false,
                })),
                // Tool failures are results, not protocol errors: the model
                // should see the message and adjust.
                Err(err) => Ok(json!({
                    "content": [{"type": "text", "text": format!("{err:#}")}],
                    "isError": true,
                })),
            }
        }
        other => Err(format!("unknown method `{other}`")),
    };

    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
        Err(message) => error_response(id, -32601, &message),
    })
}

fn error_response(id: Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message},
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dummy arguments that satisfy a tool's own schema: enum values when the
    /// schema names them, otherwise a placeholder per declared type.
    fn synthesized_args(schema: &Value) -> Value {
        let mut object = serde_json::Map::new();
        if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
            for (key, property) in properties {
                let value = if let Some(first) = property
                    .get("enum")
                    .and_then(Value::as_array)
                    .and_then(|options| options.first())
                {
                    first.clone()
                } else {
                    match property.get("type").and_then(Value::as_str) {
                        Some("integer") | Some("number") => Value::from(1),
                        Some("boolean") => Value::from(true),
                        Some("array") => Value::Array(Vec::new()),
                        Some("object") => Value::Object(Default::default()),
                        _ => Value::from("x"),
                    }
                };
                object.insert(key.clone(), value);
            }
        }
        Value::Object(object)
    }

    /// Every tool whose built request is classified above `read` must be
    /// refused for a read bearer — before the daemon is ever dialed. This
    /// walks the real tool list, so a new tool is covered the day it is
    /// added. Providing `session_id` directly keeps `bind_session_arguments`
    /// from dialing the daemon; the access gate runs before `send`.
    #[test]
    fn every_tool_above_read_is_refused_for_a_read_bearer() {
        let temp = tempfile::tempdir().unwrap();
        let paths = crate::paths::AppPaths {
            config_dir: temp.path().join("config"),
            data_dir: temp.path().join("data"),
            state_dir: temp.path().join("state"),
            cache_dir: temp.path().join("cache"),
            database_path: temp.path().join("data/archductor.db"),
            logs_dir: temp.path().join("state/logs"),
        };
        let client = ArchcarClient::local(&paths);
        let options = McpOptions::new(false, McpProfile::Full)
            .with_access(crate::archcar::access::AccessLevel::Read);

        let mut refused = 0;
        for tool in tools() {
            let args = synthesized_args(&(tool.schema)());
            let request = (tool.build)(&args).unwrap_or_else(|err| {
                panic!(
                    "`{}` refused synthesized args, so this test cannot reach \
                     its access gate — teach synthesized_args its shape: {err}",
                    tool.name
                )
            });
            let needed = crate::archcar::access::required_access(&request);
            if needed == crate::archcar::access::AccessLevel::Read {
                continue;
            }
            let err = call_tool(&client, tool.name, &args, options).expect_err(tool.name);
            assert!(
                err.to_string().contains("needs access level"),
                "`{}`: {err}",
                tool.name
            );
            refused += 1;
        }
        // The surface is mostly mutating; a shrunken count means the gate
        // silently stopped covering tools.
        assert!(refused >= 20, "only {refused} tools were access-gated");
    }

    #[test]
    fn an_archductor_session_gets_the_archductor_profile() {
        let session = McpOptions::new(false, McpProfile::Session);
        assert_eq!(
            session.for_session_environment(Some("4")).profile,
            McpProfile::Archductor
        );
        assert_eq!(
            session.for_session_environment(None).profile,
            McpProfile::Session
        );
        assert_eq!(
            session.for_session_environment(Some(" ")).profile,
            McpProfile::Session
        );
        // A device registered for the full surface keeps it.
        let full = McpOptions::new(false, McpProfile::Full);
        assert_eq!(
            full.for_session_environment(Some("4")).profile,
            McpProfile::Full
        );
        assert_eq!(
            McpProfile::parse("archductor").unwrap(),
            McpProfile::Archductor
        );
    }

    #[test]
    fn the_archductor_profile_is_a_full_manager_but_does_not_ship() {
        let tools = tools();
        let names: Vec<&str> = tools
            .iter()
            .filter(|tool| McpProfile::Archductor.includes(tool))
            .map(|tool| tool.name)
            .collect();
        // Every name in the list is a real tool.
        assert_eq!(names.len(), ARCHDUCTOR_PROFILE_TOOLS.len(), "{names:?}");
        for wanted in [
            "list_attention",
            "read_chat",
            "send_prompt",
            "my_targets",
            "create_workspace",
            "rename_workspace",
            "archive_workspace",
            "restore_workspace",
            "delete_workspace",
            "create_chat",
            "rename_chat",
            "archive_chat",
            "reopen_chat",
            "start_session",
            "stop_session",
            "interrupt_turn",
            "ask_decision",
            "withdraw_decision",
        ] {
            assert!(names.contains(&wanted), "{wanted} missing from {names:?}");
        }
        for refused in [
            "create_pull_request",
            "draft_pull_request",
            "start_background_task",
            "set_workspace_context",
            "save_summary",
        ] {
            assert!(!names.contains(&refused), "{refused} must not be offered");
        }
        // The full surface carries every manager tool too.
        for name in &names {
            assert!(
                McpProfile::Full.includes(tools.iter().find(|tool| tool.name == *name).unwrap()),
                "{name}"
            );
        }
    }

    /// Each manager tool sends the same daemon request the CLI sends for the
    /// same action.
    #[test]
    fn the_manager_tools_send_the_cli_requests() {
        let tools = tools();
        let build = |name: &str, args: Value| {
            let tool = tools.iter().find(|tool| tool.name == name).unwrap();
            (tool.build)(&args).unwrap()
        };
        assert_eq!(
            build(
                "rename_workspace",
                json!({"workspace": "berlin", "new_name": "paris"})
            ),
            ArchcarRequest::RenameWorkspace {
                workspace: "berlin".into(),
                new_name: "paris".into(),
            }
        );
        assert_eq!(
            build("restore_workspace", json!({"workspace": "berlin"})),
            ArchcarRequest::RestoreWorkspace {
                workspace: "berlin".into()
            }
        );
        // `archductor workspace delete` removes the worktree and the branch
        // unless told to keep them; the tool defaults the same way.
        assert_eq!(
            build("delete_workspace", json!({"workspace": "berlin"})),
            ArchcarRequest::DeleteWorkspace {
                workspace: "berlin".into(),
                remove_worktree: true,
                delete_branch: true,
            }
        );
        assert_eq!(
            build(
                "delete_workspace",
                json!({"workspace": "berlin", "keep_worktree": true, "keep_branch": true})
            ),
            ArchcarRequest::DeleteWorkspace {
                workspace: "berlin".into(),
                remove_worktree: false,
                delete_branch: false,
            }
        );
        assert_eq!(
            build(
                "create_chat",
                json!({"workspace": "berlin", "provider": "gemini"})
            ),
            ArchcarRequest::CreateChatThread {
                workspace: "berlin".into(),
                provider: "gemini".into(),
                title: "New chat".into(),
            }
        );
        assert_eq!(
            build(
                "rename_chat",
                json!({"workspace": "berlin", "thread_id": 7, "title": "Fix login"})
            ),
            ArchcarRequest::ApplyAgentContext {
                workspace: "berlin".into(),
                thread_id: Some(7),
                workspace_name: None,
                branch_name: None,
                chat_title: Some("Fix login".into()),
                summary: None,
                chat_summary: None,
            }
        );
        assert_eq!(
            build("archive_chat", json!({"thread_id": 7})),
            ArchcarRequest::CloseChatThread { thread_id: 7 }
        );
        assert_eq!(
            build("reopen_chat", json!({"thread_id": 7})),
            ArchcarRequest::ReopenChatThread { thread_id: 7 }
        );
        assert_eq!(
            build(
                "start_session",
                json!({"workspace": "berlin", "thread_id": 7, "provider": "claude"})
            ),
            ArchcarRequest::EnsureChatThreadSession {
                workspace: "berlin".into(),
                thread_id: 7,
                kind: crate::workspace::SessionKind::CLAUDE,
                harness: None,
            }
        );
        assert_eq!(
            build("stop_session", json!({"session_id": 31})),
            ArchcarRequest::KillSession { session_id: 31 }
        );
        assert_eq!(
            build("interrupt_turn", json!({"session_id": 31})),
            ArchcarRequest::InterruptTurn { session_id: 31 }
        );
        // send_prompt reaches any managed provider, not only codex and claude.
        match build(
            "send_prompt",
            json!({"thread_id": 7, "prompt": "go on", "session_kind": "gemini"}),
        ) {
            ArchcarRequest::QueueChatInput { session_kind, .. } => {
                assert_eq!(session_kind, crate::workspace::SessionKind::new("gemini"))
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    /// A daemon that answers exactly one request over the remote transport.
    fn one_shot_daemon(reply: Value) -> (String, std::thread::JoinHandle<ArchcarRequest>) {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut token = String::new();
            reader.read_line(&mut token).unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let request: crate::archcar::protocol::RpcEnvelope<ArchcarRequest> =
                serde_json::from_str(&line).unwrap();
            let mut writer = stream;
            let envelope = json!({"id": request.id, "payload": reply});
            writer
                .write_all(format!("{envelope}\n").as_bytes())
                .unwrap();
            request.payload
        });
        (address, handle)
    }

    fn snapshot_reply(live_session: Option<Value>) -> Value {
        let mut snapshot = json!({
            "thread_id": 7,
            "messages": [],
            "events": [],
            "provider_events": [],
            "queued_inputs": [],
        });
        if let Some(live) = live_session {
            snapshot["live_session"] = live;
        }
        json!({"type": "chat_snapshot", "snapshot": snapshot})
    }

    #[test]
    fn stopping_a_chat_finds_the_session_running_it() {
        let (address, daemon) = one_shot_daemon(snapshot_reply(Some(json!({
            "session_id": 31,
            "status": "running",
            "runtime_state": "running",
            "ready": true,
        }))));
        let client = ArchcarClient::remote(address, "token");
        let tools = tools();
        let stop = tools
            .iter()
            .find(|tool| tool.name == "stop_session")
            .unwrap();
        let bound = bind_session_arguments(
            &client,
            stop,
            &json!({"thread_id": 7}),
            McpProfile::Archductor,
        )
        .unwrap();
        assert_eq!(bound["session_id"], 31);
        assert_eq!(
            (stop.build)(&bound).unwrap(),
            ArchcarRequest::KillSession { session_id: 31 }
        );
        assert_eq!(
            daemon.join().unwrap(),
            ArchcarRequest::GetChatSnapshot {
                thread_id: 7,
                include_provider_events: Some(false),
            }
        );
    }

    #[test]
    fn stopping_a_chat_with_no_session_says_so() {
        let (address, daemon) = one_shot_daemon(snapshot_reply(None));
        let client = ArchcarClient::remote(address, "token");
        let tools = tools();
        let interrupt = tools
            .iter()
            .find(|tool| tool.name == "interrupt_turn")
            .unwrap();
        let err = bind_session_arguments(
            &client,
            interrupt,
            &json!({"thread_id": 7}),
            McpProfile::Archductor,
        )
        .unwrap_err();
        assert!(err.to_string().contains("no running session"), "{err}");
        daemon.join().unwrap();
        // An explicit session id needs no lookup at all.
        let offline = ArchcarClient::remote("127.0.0.1:1", "unused");
        let bound = bind_session_arguments(
            &offline,
            interrupt,
            &json!({"session_id": 31, "thread_id": 7}),
            McpProfile::Archductor,
        )
        .unwrap();
        assert_eq!(bound["session_id"], 31);
    }

    #[test]
    fn an_archductor_names_its_own_targets_explicitly() {
        // No daemon is reachable: the Archductor profile must not need one to
        // bind, and must not fill in the hidden home or its own chat.
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");
        let tools = tools();
        let read_chat = tools.iter().find(|tool| tool.name == "read_chat").unwrap();
        let bound = bind_session_arguments(
            &client,
            read_chat,
            &json!({"thread_id": 12}),
            McpProfile::Archductor,
        )
        .unwrap();
        assert_eq!(bound, json!({"thread_id": 12}));
        let summary = tools
            .iter()
            .find(|tool| tool.name == "get_summary")
            .unwrap();
        let bound =
            bind_session_arguments(&client, summary, &json!({}), McpProfile::Archductor).unwrap();
        assert!(bound.get("workspace").is_none(), "{bound}");
    }
    use crate::test_support::EnvGuard;

    #[test]
    fn every_tool_has_a_unique_name_and_an_object_schema() {
        let tools = tools();
        let mut names: Vec<&str> = tools.iter().map(|tool| tool.name).collect();
        names.sort_unstable();
        let unique = names.len();
        names.dedup();
        assert_eq!(names.len(), unique, "duplicate tool names");

        for tool in &tools {
            let schema = (tool.schema)();
            assert_eq!(schema["type"], "object", "{} schema", tool.name);
            assert!(!tool.description.is_empty(), "{} description", tool.name);
        }
    }

    #[test]
    fn read_only_mode_hides_mutating_tools() {
        let all = tool_definitions(McpOptions::default());
        let safe = tool_definitions(McpOptions::new(true, McpProfile::Full));

        assert!(safe.len() < all.len());
        let safe_names: Vec<&str> = safe
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert!(safe_names.contains(&"list_workspaces"));
        assert!(!safe_names.contains(&"create_pull_request"));
        assert!(!safe_names.contains(&"start_background_task"));
    }

    #[test]
    fn tool_arguments_map_onto_archcar_requests() {
        let tools = tools();
        let find = |name: &str| tools.iter().find(|tool| tool.name == name).unwrap();

        let request = (find("create_task").build)(&json!({
            "workspace": "berlin",
            "title": "Wire the Context tab",
            "intended_areas": ["desktop/src", "crates/core"],
        }))
        .unwrap();
        assert_eq!(
            request,
            ArchcarRequest::CreateTask {
                workspace: "berlin".to_owned(),
                title: "Wire the Context tab".to_owned(),
                body: String::new(),
                intended_areas: vec!["desktop/src".to_owned(), "crates/core".to_owned()],
            }
        );

        let request = (find("update_task").build)(&json!({
            "workspace": "berlin",
            "task_id": 3,
            "status": "blocked",
            "blocked_reason": "waiting on gh auth",
        }))
        .unwrap();
        let ArchcarRequest::UpdateTask { update, .. } = request else {
            panic!("expected update_task");
        };
        assert_eq!(update.status.as_deref(), Some("blocked"));
        assert_eq!(
            update.blocked_reason,
            Some(Some("waiting on gh auth".to_owned()))
        );

        // Missing required arguments are rejected before any RPC is sent.
        let err = (find("create_task").build)(&json!({"title": "no workspace"})).unwrap_err();
        assert!(err.to_string().contains("workspace"), "{err}");
    }

    #[test]
    fn mcp_exposes_context_management_tools() {
        let names: Vec<&str> = tools().into_iter().map(|tool| tool.name).collect();

        assert!(names.contains(&"refresh_summary"));
        assert!(names.contains(&"get_context_briefing"));
        assert!(names.contains(&"sync_chat_tasks"));
        assert!(names.contains(&"create_task"));
        assert!(names.contains(&"update_task"));
        assert!(names.contains(&"get_summary"));
        assert!(names.contains(&"save_summary"));

        // The briefing is read-only; refresh mutates stored summaries.
        let read_only: Vec<Value> = tool_definitions(McpOptions::new(true, McpProfile::Full));
        let read_only_names: Vec<&str> = read_only
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert!(read_only_names.contains(&"get_context_briefing"));
        assert!(!read_only_names.contains(&"refresh_summary"));
    }

    #[test]
    fn refresh_summary_tool_builds_archcar_request() {
        let tools = tools();
        let tool = tools
            .iter()
            .find(|tool| tool.name == "refresh_summary")
            .unwrap();
        let req = (tool.build)(&json!({
            "workspace": "berlin",
            "scope_type": "session",
            "scope_id": 7
        }))
        .unwrap();

        assert!(matches!(
            req,
            ArchcarRequest::RefreshSummary { ref workspace, ref scope_type, scope_id: Some(7) }
                if workspace == "berlin" && scope_type == "session"
        ));

        // Scope defaults to the workspace summary.
        let req = (tool.build)(&json!({"workspace": "berlin"})).unwrap();
        assert!(matches!(
            req,
            ArchcarRequest::RefreshSummary { ref scope_type, scope_id: None, .. }
                if scope_type == "workspace"
        ));

        let briefing = tools
            .iter()
            .find(|tool| tool.name == "get_context_briefing")
            .unwrap();
        let req = (briefing.build)(&json!({"workspace": "berlin", "thread_id": 4})).unwrap();
        assert!(matches!(
            req,
            ArchcarRequest::GetContextBriefing { ref workspace, thread_id: Some(4) }
                if workspace == "berlin"
        ));
    }

    #[test]
    fn draft_pr_defaults_and_background_task_defaults_are_conservative() {
        let tools = tools();
        let find = |name: &str| tools.iter().find(|tool| tool.name == name).unwrap();

        let request = (find("create_pull_request").build)(&json!({"workspace": "berlin"})).unwrap();
        let ArchcarRequest::CreatePullRequest { draft, .. } = request else {
            panic!("expected create_pull_request");
        };
        assert!(draft, "PRs should default to draft");

        let request = (find("start_background_task").build)(
            &json!({"repository": "demo", "prompt": "do it"}),
        )
        .unwrap();
        let ArchcarRequest::StartBackgroundTask { input } = request else {
            panic!("expected start_background_task");
        };
        assert!(
            !input.open_pr,
            "background tasks should not open PRs unasked"
        );
        assert!(input.run_checks);
        assert_eq!(input.provider, "codex");
    }

    #[test]
    fn initialize_and_tools_list_answer_without_a_daemon() {
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");

        let initialized = handle_message(
            &client,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
            McpOptions::default(),
        )
        .expect("response");
        let value: Value = serde_json::from_str(&initialized).unwrap();
        assert_eq!(value["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(value["result"]["serverInfo"]["name"], SERVER_NAME);

        let listed = handle_message(
            &client,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            McpOptions::default(),
        )
        .expect("response");
        let value: Value = serde_json::from_str(&listed).unwrap();
        assert!(value["result"]["tools"].as_array().unwrap().len() > 10);
    }

    #[test]
    fn notifications_get_no_reply_and_unknown_methods_error() {
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");

        assert!(handle_message(
            &client,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            McpOptions::default(),
        )
        .is_none());

        let response = handle_message(
            &client,
            r#"{"jsonrpc":"2.0","id":7,"method":"resources/list"}"#,
            McpOptions::default(),
        )
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["error"]["code"], -32601);
    }

    #[test]
    fn the_session_profile_exposes_only_the_context_tools() {
        let names: Vec<String> = tool_definitions(McpOptions::new(false, McpProfile::Session))
            .into_iter()
            .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
            .collect();

        assert!(
            names.contains(&"set_workspace_context".to_owned()),
            "{names:?}"
        );
        assert!(names.contains(&"update_task".to_owned()), "{names:?}");
        assert!(names.contains(&"set_chat_context".to_owned()), "{names:?}");
        // A session does not need to create or archive workspaces to keep its
        // own context current, and every extra tool is paid for on every turn.
        assert!(!names.contains(&"create_workspace".to_owned()), "{names:?}");
        assert!(
            !names.contains(&"create_pull_request".to_owned()),
            "{names:?}"
        );
        assert_eq!(names.len(), SESSION_PROFILE_TOOLS.len());
    }

    fn workspace_summary(name: &str, path: &str) -> ArchcarWorkspaceSummary {
        serde_json::from_value(json!({
            "id": 1,
            "name": name,
            "repository_name": "repo",
            "path": path,
            "branch": "b",
            "base_ref": "main",
            "status": "active",
            "open_todos": 0,
            "active_sessions": 0,
            "run_running": false,
            "changed_files": 0,
            "diff_additions": 0,
            "diff_deletions": 0,
            "updated_at": "now",
        }))
        .expect("workspace summary")
    }

    #[test]
    fn a_renamed_workspace_is_found_by_path_when_the_env_name_is_stale() {
        let workspaces = vec![workspace_summary("fix-mcp-server", "/ws/tinycore")];

        // The env name survives while it still exists.
        assert_eq!(
            resolve_default_workspace(
                Some("fix-mcp-server".to_owned()),
                &workspaces,
                Some("/ws/tinycore/sub".into()),
            )
            .as_deref(),
            Some("fix-mcp-server")
        );
        // A stale env name resolves through the unchanged directory instead.
        assert_eq!(
            resolve_default_workspace(
                Some("tinycore".to_owned()),
                &workspaces,
                Some("/ws/tinycore/sub".into()),
            )
            .as_deref(),
            Some("fix-mcp-server")
        );
        // No name and no matching directory binds nothing.
        assert_eq!(
            resolve_default_workspace(None, &workspaces, Some("/elsewhere".into())),
            None
        );
    }

    #[test]
    fn a_session_cannot_reach_a_workspace_that_is_not_its_own() {
        let mut env = EnvGuard::lock();
        env.set(WORKSPACE_ENV, "berlin");
        // Unreachable address: binding has to refuse before anything is dialed.
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");
        let tools = tools();
        let tool = tools
            .iter()
            .find(|tool| tool.name == "set_workspace_context")
            .expect("set_workspace_context tool");

        let refused = bind_session_arguments(
            &client,
            tool,
            &json!({"workspace": "lisbon", "summary": "hi"}),
            McpProfile::Session,
        )
        .unwrap_err();

        // Omitting the workspace is fine — it binds to this session's own.
        let bound = bind_session_arguments(
            &client,
            tool,
            &json!({"summary": "hi"}),
            McpProfile::Session,
        )
        .unwrap();

        // The full profile is the cross-workspace surface and keeps its argument.
        let full = bind_session_arguments(
            &client,
            tool,
            &json!({"workspace": "lisbon", "summary": "hi"}),
            McpProfile::Full,
        )
        .unwrap();
        drop(env);

        assert!(refused.to_string().contains("berlin"), "{refused}");
        assert!(refused.to_string().contains("lisbon"), "{refused}");
        assert_eq!(bound["workspace"], "berlin");
        assert_eq!(full["workspace"], "lisbon");
    }

    #[test]
    fn a_workspaces_former_name_still_reaches_it_after_a_rename() {
        // `set_workspace_context` renames the workspace out from under the name
        // the session was given, so the next call carries a name the daemon no
        // longer has. That is this session's own workspace, not another one.
        let known = vec!["lisbon".to_owned(), "fix-mcp-server".to_owned()];

        assert!(supplied_is_session_workspace(
            "gnome",
            "fix-mcp-server",
            Some(&known)
        ));
        assert!(supplied_is_session_workspace(
            "fix-mcp-server",
            "fix-mcp-server",
            Some(&known)
        ));
        // A workspace that still exists is somebody else's, renamed or not.
        assert!(!supplied_is_session_workspace(
            "lisbon",
            "fix-mcp-server",
            Some(&known)
        ));
        // Without the daemon's list a stale name is indistinguishable from
        // another workspace, so only the exact name passes.
        assert!(!supplied_is_session_workspace(
            "gnome",
            "fix-mcp-server",
            None
        ));
    }

    #[test]
    fn a_session_cannot_retitle_another_chat() {
        let mut env = EnvGuard::lock();
        env.set(WORKSPACE_ENV, "berlin");
        env.set(THREAD_ENV, "4");
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");
        let tools = tools();
        let tool = tools
            .iter()
            .find(|tool| tool.name == "set_workspace_context")
            .expect("set_workspace_context tool");

        let refused = bind_session_arguments(
            &client,
            tool,
            &json!({"thread_id": 9, "chat_title": "Something Else"}),
            McpProfile::Session,
        )
        .unwrap_err();
        let bound = bind_session_arguments(
            &client,
            tool,
            &json!({"chat_title": "This Chat"}),
            McpProfile::Session,
        )
        .unwrap();
        drop(env);

        assert!(refused.to_string().contains("chat 9"), "{refused}");
        assert_eq!(bound["thread_id"], 4);
    }

    #[test]
    fn a_full_profile_tool_is_refused_under_the_session_profile() {
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");

        let err = call_tool(
            &client,
            "create_pull_request",
            &json!({"workspace": "berlin"}),
            McpOptions::new(false, McpProfile::Session),
        )
        .unwrap_err();

        assert!(err.to_string().contains("tool profile"), "{err}");
    }

    #[test]
    fn set_workspace_context_needs_something_to_set() {
        let tools = tools();
        let tool = tools
            .iter()
            .find(|tool| tool.name == "set_workspace_context")
            .expect("set_workspace_context tool");

        let err = (tool.build)(&json!({"workspace": "berlin"})).unwrap_err();
        assert!(err.to_string().contains("at least one"), "{err}");

        let request = (tool.build)(&json!({
            "workspace": "berlin",
            "thread_id": 4,
            "summary": "Retry backoff fixed; tests still to write.",
            "chat_title": "Billing Webhook Retries",
        }))
        .unwrap();
        assert!(matches!(
            request,
            ArchcarRequest::ApplyAgentContext {
                thread_id: Some(4),
                ref chat_title,
                ref summary,
                ..
            } if chat_title.as_deref() == Some("Billing Webhook Retries")
                && summary.as_deref() == Some("Retry backoff fixed; tests still to write.")
        ));
    }

    #[test]
    fn set_chat_context_writes_the_chat_summary_not_the_workspace_one() {
        let tools = tools();
        let tool = tools
            .iter()
            .find(|tool| tool.name == "set_chat_context")
            .expect("set_chat_context tool");

        let err = (tool.build)(&json!({"workspace": "berlin", "summary": "hi"})).unwrap_err();
        assert!(err.to_string().contains("thread_id"), "{err}");
        let err = (tool.build)(&json!({"workspace": "berlin", "thread_id": 4})).unwrap_err();
        assert!(err.to_string().contains("at least one"), "{err}");

        let request = (tool.build)(&json!({
            "workspace": "berlin",
            "thread_id": 4,
            "summary": "Asked to fix webhook retries; backoff done, tests next.",
        }))
        .unwrap();
        assert!(matches!(
            request,
            ArchcarRequest::ApplyAgentContext {
                thread_id: Some(4),
                summary: None,
                workspace_name: None,
                branch_name: None,
                ref chat_summary,
                ..
            } if chat_summary.as_deref()
                == Some("Asked to fix webhook retries; backoff done, tests next.")
        ));
        // A session sees it, and binds it to its own chat like the workspace tool.
        assert!(McpProfile::Session.includes(tool));
    }

    #[test]
    fn a_mutating_tool_is_refused_in_read_only_mode_before_dialing_the_daemon() {
        let client = ArchcarClient::remote("127.0.0.1:1", "unused");

        let err = call_tool(
            &client,
            "create_pull_request",
            &json!({"workspace": "berlin"}),
            McpOptions::new(true, McpProfile::Full),
        )
        .unwrap_err();

        assert!(err.to_string().contains("read-only"), "{err}");
    }
}
