//! A daemon scripted in memory: as much of one as a copy or a move touches.
//!
//! For tests of anything that copies or moves a workspace, here and in the
//! surfaces that call [`super::transfer`]: they drive the real orchestration
//! against two of these instead of scripting its requests a second time.
//! No socket, no git, no SQLite.

use crate::archcar::protocol::{
    ArchcarChatLiveSession, ArchcarChatSnapshot, ArchcarChatThread, ArchcarChatTranscriptMessage,
    ArchcarRepositorySummary, ArchcarRequest, ArchcarResponse, ArchcarWorkspaceSummary,
    QueuedArchcarInput, WorkspaceChangeScope,
};
use crate::session_kind::SessionKind;
use crate::session_state::AgentSessionState;
use crate::workspace::{ChatMessageRecord, FORKED_MESSAGE_SOURCE};

use super::MISSING_REPOSITORY_PREFIX;

/// One daemon. Change its fields to set a scene; read `asked` for what it
/// was asked, in order.
#[derive(Default)]
pub struct ScriptedDaemon {
    pub token: &'static str,
    pub repositories: Vec<ArchcarRepositorySummary>,
    pub workspaces: Vec<ArchcarWorkspaceSummary>,
    pub threads: Vec<ArchcarChatThread>,
    pub messages: Vec<ChatMessageRecord>,
    pub live_session: Option<i64>,
    pub asked: Vec<&'static str>,
}

pub fn repository(name: &str) -> ArchcarRepositorySummary {
    ArchcarRepositorySummary {
        id: 1,
        name: name.into(),
        root_path: format!("/repos/{name}"),
        default_branch: "main".into(),
        remote_name: "origin".into(),
        remote_url: Some("git@github.com:perceo/app.git".into()),
        github_repository: Some("perceo/app".into()),
        active_workspaces: 0,
        total_workspaces: 0,
    }
}

pub fn workspace(name: &str, repository: &str) -> ArchcarWorkspaceSummary {
    serde_json::from_value(serde_json::json!({
        "id": 1, "name": name, "repository_name": repository, "path": format!("/w/{name}"),
        "branch": "feature/parser", "base_ref": "origin/main", "status": "active",
        "open_todos": 0, "active_sessions": 0, "run_running": false, "changed_files": 0,
        "diff_additions": 0, "diff_deletions": 0, "updated_at": "1",
    }))
    .unwrap()
}

pub fn thread(id: i64) -> ArchcarChatThread {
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

pub fn message(role: &str, content: &str, source: &str) -> ChatMessageRecord {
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

impl ScriptedDaemon {
    /// Answer one request, or `None` for one this script has no part in.
    pub fn answer(&mut self, request: ArchcarRequest) -> Option<ArchcarResponse> {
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
                    return Some(self.note(
                        "import",
                        A::Error {
                            message: format!(
                                "{MISSING_REPOSITORY_PREFIX} git@github.com:perceo/app.git"
                            ),
                        },
                    ));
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
                visible_input,
                kind,
                session_kind,
                ..
            } => {
                // The session takes it at once.
                let shown = visible_input.as_deref().unwrap_or(&input);
                self.messages.push(message("user", shown, "user"));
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
                            editing_until: None,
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
                ("archive", A::WorkspaceUpdated { name: workspace })
            }
            _ => return None,
        };
        Some(self.note(name, reply))
    }

    fn note(&mut self, name: &'static str, reply: ArchcarResponse) -> ArchcarResponse {
        self.asked.push(name);
        reply
    }
}

impl ScriptedDaemon {
    /// A machine with the repository `app`, the workspace `berlin` on it, one
    /// chat with one message, and an agent still running in it.
    #[must_use]
    pub fn with_workspace() -> Self {
        Self {
            token: "source-token",
            repositories: vec![repository("app")],
            workspaces: vec![workspace("berlin", "app")],
            threads: vec![thread(3)],
            messages: vec![message("user", "Wire up the parser", "user")],
            live_session: Some(42),
            asked: Vec::new(),
        }
    }
}
