//! A fake daemon for the composer: one chat whose queue, modes and agent
//! session a test sets and reads back.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::archcar::protocol::{
    AgentProviderSummary, ArchcarChatLiveSession, ArchcarChatSnapshot, ArchcarChatThread,
    ArchcarInputKind, ArchcarRequest, ArchcarResponse, QueuedArchcarInput,
};
use archductor_core::chat_usage::{ChatUsage, ContextUsage, UsageTokens};
use archductor_core::provider_interactions::{ProviderInteractionRecord, ProviderInteractionStatus};
use archductor_core::provider_usage::{ProviderUsageReport, UsageMeter};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;
use archductor_core::skills::Skill;
use archductor_core::turn_stop::{CONTINUE_INPUT, ChatStop, TurnStopCause};

use crate::state::Route;
use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, Harness, HarnessBuilder, fixtures};

pub const THREAD: i64 = 7;
pub const OTHER_THREAD: i64 = 8;
pub const SESSION: i64 = 1007;
const WHEN: &str = "1766400000";

#[derive(Default)]
struct Inner {
    queue: Vec<QueuedArchcarInput>,
    next_queue_id: i64,
    plan_mode: bool,
    approval_mode: Option<String>,
    session: Option<AgentSessionState>,
    pending_plan: bool,
    context_used: Option<(i64, Option<i64>)>,
    refuse: bool,
    limit: Option<ChatStop>,
    plan_used: Option<i64>,
    /// Other chats that stopped.
    others: Vec<ChatStop>,
}

/// Cheap to clone; clones share one desk.
#[derive(Clone, Default)]
pub struct Desk {
    inner: Arc<Mutex<Inner>>,
}

fn queued(id: i64, text: &str) -> QueuedArchcarInput {
    QueuedArchcarInput {
        id,
        thread_id: THREAD,
        input: text.to_owned(),
        visible_input: Some(text.to_owned()),
        kind: ArchcarInputKind::User,
        session_kind: SessionKind::CLAUDE,
        created_at: WHEN.to_owned(),
        updated_at: WHEN.to_owned(),
        editing_until: None,
    }
}

fn thread(id: i64, provider: &str, title: &str) -> ArchcarChatThread {
    ArchcarChatThread {
        id,
        provider: provider.to_owned(),
        title: title.to_owned(),
        status: "open".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: WHEN.to_owned(),
        archived_at: None,
    }
}

fn agent(key: &str, name: &str) -> AgentProviderSummary {
    AgentProviderSummary {
        provider_key: key.to_owned(),
        display_name: name.to_owned(),
        default_command: key.to_owned(),
        launchable: true,
        managed: true,
        tier: "full".to_owned(),
        auth_guidance: String::new(),
    }
}

fn skill(name: &str, description: &str) -> Skill {
    Skill {
        name: name.to_owned(),
        description: description.to_owned(),
        providers: vec!["claude".to_owned()],
        plugin: false,
    }
}

fn plan(percent_used: i64) -> ProviderUsageReport {
    ProviderUsageReport {
        provider_key: "claude".to_owned(),
        display_name: "Claude".to_owned(),
        status: "ok".to_owned(),
        plan: None,
        account: None,
        message: None,
        meters: vec![UsageMeter {
            label: "Session".to_owned(),
            percent_used,
            detail: None,
            resets_at: None,
            severity: "normal".to_owned(),
        }],
        manage_url: None,
        checked_at: 0,
    }
}

fn plan_request() -> ProviderInteractionRecord {
    ProviderInteractionRecord {
        id: "plan-1".to_owned(),
        provider_key: "claude".to_owned(),
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        thread_id: THREAD,
        session_id: SESSION,
        native_session_id: None,
        native_id: "native-1".to_owned(),
        kind: ProviderInteractionKind::PlanApproval,
        title: "Proposed plan".to_owned(),
        detail: "1. Persist the next fire time.".to_owned(),
        questions: Vec::new(),
        auto_resolution_ms: None,
        plan_path: None,
        native_request: serde_json::Value::Null,
        request_fingerprint: String::new(),
        status: ProviderInteractionStatus::Pending,
        resolution: None,
        native_response: None,
        error: None,
        created_at: WHEN.to_owned(),
        resolved_at: None,
        consumed_at: None,
    }
}

/// The chat, stopped at its 5-hour limit until `resets_at`.
pub fn five_hour_limit(resets_at: i64) -> ChatStop {
    ChatStop {
        id: 31,
        thread_id: THREAD,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        chat_title: "Retry queue".to_owned(),
        provider: "claude".to_owned(),
        cause: TurnStopCause::UsageLimit,
        window: Some("five_hour".to_owned()),
        resets_at: Some(resets_at),
        stopped_at: resets_at - 9_000,
        cleared_at: None,
        waiting_messages: 0,
        holds_queue: true,
        sends_at: Some(resets_at + 60),
        parked: false,
        continuing: false,
        can_continue: true,
        cut_off_again: false,
        continues_at: Some(resets_at + 60),
        shapes: Vec::new(),
    }
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Put `texts` in the queue, in order. Their ids count from one.
    pub fn queue(&self, texts: &[&str]) {
        let mut inner = self.lock();
        for text in texts {
            inner.next_queue_id += 1;
            let id = inner.next_queue_id;
            inner.queue.push(queued(id, text));
        }
    }

    /// Queue a message that says one thing to the agent and another to people.
    pub fn queue_as(&self, input: &str, visible: &str) {
        self.queue(&[input]);
        let mut inner = self.lock();
        let queued = inner.queue.last_mut().expect("just queued");
        queued.visible_input = Some(visible.to_owned());
    }

    /// The first message leaves the queue.
    pub fn send_first(&self) {
        self.lock().queue.remove(0);
    }

    pub fn queued(&self) -> Vec<String> {
        self.lock().queue.iter().map(|queued| queued.input.clone()).collect()
    }

    /// Give the chat an agent session in this state, or none.
    pub fn set_session(&self, session: Option<AgentSessionState>) {
        self.lock().session = session;
    }

    /// Refuse everything that would change the chat.
    pub fn refuse(&self, refuse: bool) {
        self.lock().refuse = refuse;
    }

    pub fn set_limit(&self, limit: Option<ChatStop>) {
        self.lock().limit = limit;
    }

    pub fn set_other_stops(&self, others: Vec<ChatStop>) {
        self.lock().others = others;
    }

    pub fn set_pending_plan(&self, pending: bool) {
        self.lock().pending_plan = pending;
    }

    pub fn set_context_used(&self, used: i64, window: Option<i64>) {
        self.lock().context_used = Some((used, window));
    }

    /// How much of the Claude plan's session limit is used, in percent.
    pub fn set_plan_used(&self, percent: i64) {
        self.lock().plan_used = Some(percent);
    }

    /// The fixture inventory, with this desk's chat in its first workspace.
    pub fn daemon(&self) -> FakeDaemon {
        self.daemon_with(&FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD))
    }

    /// The same, with the rows of `chat`.
    pub fn daemon_with(&self, chat: &FakeChat) -> FakeDaemon {
        let daemon = chat.daemon();
        let desk = self.clone();
        daemon.respond(move |request| desk.answer(request));
        daemon
    }

    pub fn open(&self) -> Harness {
        self.open_in(Harness::builder())
    }

    pub fn open_in(&self, builder: HarnessBuilder) -> Harness {
        let name = fixtures::FIRST_WORKSPACE.to_owned();
        builder.daemon(self.daemon()).route(Route::Workspace { name }).start()
    }

    /// Open with no agent at work anywhere.
    pub fn open_idle(&self) -> Harness {
        let daemon = self.daemon();
        daemon.update_inventory(|inventory| {
            for workspace in &mut inventory.workspaces {
                workspace.active_sessions = 0;
            }
        });
        let name = fixtures::FIRST_WORKSPACE.to_owned();
        Harness::builder().daemon(daemon).route(Route::Workspace { name }).start()
    }

    fn snapshot(inner: &Inner) -> ArchcarResponse {
        ArchcarResponse::ChatSnapshot {
            snapshot: ArchcarChatSnapshot {
                thread_id: THREAD,
                messages: Vec::new(),
                events: Vec::new(),
                provider_events: Vec::new(),
                queued_inputs: inner.queue.clone(),
                live_session: inner.session.map(|runtime_state| ArchcarChatLiveSession {
                    session_id: SESSION,
                    status: "running".to_owned(),
                    runtime_state,
                    ready: runtime_state == AgentSessionState::WaitingForInput,
                    capabilities: None,
                }),
                approval_mode: inner.approval_mode.clone(),
            },
        }
    }

    fn refused() -> ArchcarResponse {
        ArchcarResponse::Error {
            message: "the agent is not signed in".to_owned(),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let mut inner = self.lock();
        let changes = matches!(
            request,
            ArchcarRequest::QueueChatInput { .. }
                | ArchcarRequest::SendInput { .. }
                | ArchcarRequest::SetChatPlanMode { .. }
                | ArchcarRequest::SetChatApprovalMode { .. }
                | ArchcarRequest::EnsureChatThreadSession { .. }
                | ArchcarRequest::SaveChatPaste { .. }
                | ArchcarRequest::ContinueChat { .. }
                | ArchcarRequest::ResumeInterruptedChats
                | ArchcarRequest::SaveQueuedChatInput { .. }
        );
        if changes && inner.refuse {
            return Some(Self::refused());
        }
        match request {
            ArchcarRequest::GetProviderUsage { .. } => {
                let percent = inner.plan_used?;
                Some(ArchcarResponse::ProviderUsage { providers: vec![plan(percent)], collected_at: 0 })
            }
            ArchcarRequest::ListChatThreads { workspace } if workspace == fixtures::FIRST_WORKSPACE => {
                Some(ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: vec![
                        thread(THREAD, "claude", "Retry queue"),
                        thread(OTHER_THREAD, "codex", "Second chat"),
                    ],
                })
            }
            ArchcarRequest::GetChatSnapshot { thread_id, .. } if *thread_id == THREAD => {
                Some(Self::snapshot(&inner))
            }
            ArchcarRequest::ListProviderInteractions { thread_id: Some(THREAD), .. } => {
                Some(ArchcarResponse::ProviderInteractions {
                    interactions: if inner.pending_plan { vec![plan_request()] } else { Vec::new() },
                })
            }
            ArchcarRequest::ListChatStops { .. } => {
                Some(ArchcarResponse::ChatStops {
                    stops: inner.limit.iter().chain(&inner.others).cloned().collect(),
                })
            }
            ArchcarRequest::ResumeInterruptedChats => {
                let Inner { limit, others, .. } = &mut *inner;
                for stop in limit.iter_mut().chain(others) {
                    stop.continuing = true;
                    stop.can_continue = false;
                }
                Some(ArchcarResponse::ChatStops { stops: limit.iter().cloned().collect() })
            }
            ArchcarRequest::ContinueChat { cancel, .. } => {
                let limit = inner.limit.as_mut()?;
                limit.continuing = !cancel;
                limit.can_continue = *cancel;
                let stops = vec![limit.clone()];
                // As the daemon does: the request to continue goes first.
                inner.queue.retain(|queued| queued.input != CONTINUE_INPUT);
                if !cancel {
                    let mut request = queued(99, CONTINUE_INPUT);
                    request.visible_input = Some("Continue".to_owned());
                    inner.queue.insert(0, request);
                }
                Some(ArchcarResponse::ChatStops { stops })
            }
            ArchcarRequest::GetChatPlan { thread_id } | ArchcarRequest::SetChatPlanMode { thread_id, .. }
                if *thread_id == THREAD =>
            {
                if let ArchcarRequest::SetChatPlanMode { plan_mode, .. } = request {
                    inner.plan_mode = *plan_mode;
                }
                Some(ArchcarResponse::ChatPlan {
                    thread_id: THREAD,
                    plan_mode: inner.plan_mode,
                    plan_path: None,
                    plan_markdown: None,
                })
            }
            ArchcarRequest::SetChatApprovalMode { mode, .. } => {
                inner.approval_mode = Some(mode.clone());
                Some(ArchcarResponse::Ack)
            }
            ArchcarRequest::QueueChatInput { input, .. } => {
                inner.next_queue_id += 1;
                let input = queued(inner.next_queue_id, input);
                inner.queue.push(input.clone());
                Some(ArchcarResponse::QueuedChatInput { input })
            }
            ArchcarRequest::MoveQueuedChatInput { queue_id, up } => {
                let at = inner.queue.iter().position(|queued| queued.id == *queue_id)?;
                let to = if *up { at.checked_sub(1)? } else { at + 1 };
                if to < inner.queue.len() {
                    inner.queue.swap(at, to);
                }
                Some(ArchcarResponse::QueuedChatInputs {
                    thread_id: THREAD,
                    inputs: inner.queue.clone(),
                })
            }
            ArchcarRequest::EditQueuedChatInput { queue_id, editing } => {
                let queued = inner.queue.iter_mut().find(|queued| queued.id == *queue_id)?;
                queued.editing_until = editing.then_some(1);
                Some(ArchcarResponse::QueuedChatInput { input: queued.clone() })
            }
            ArchcarRequest::SaveQueuedChatInput { queue_id, input, visible_input } => {
                let queued = inner.queue.iter_mut().find(|queued| queued.id == *queue_id)?;
                queued.editing_until = None;
                queued.input.clone_from(input);
                queued.visible_input.clone_from(visible_input);
                Some(ArchcarResponse::QueuedChatInput { input: queued.clone() })
            }
            ArchcarRequest::RemoveQueuedChatInput { queue_id } => {
                let at = inner.queue.iter().position(|queued| queued.id == *queue_id)?;
                let input = inner.queue.remove(at);
                Some(ArchcarResponse::QueuedChatInput { input })
            }
            ArchcarRequest::SendInput { .. }
            | ArchcarRequest::InterruptTurn { .. }
            | ArchcarRequest::SetSessionModel { .. }
            | ArchcarRequest::SetSessionEffort { .. }
            | ArchcarRequest::SetSessionFastMode { .. }
            | ArchcarRequest::EnsureChatThreadSession { .. }
            | ArchcarRequest::ResolveProviderInteraction { .. } => Some(ArchcarResponse::Ack),
            ArchcarRequest::SpawnSession { workspace, kind, .. } => {
                Some(ArchcarResponse::SessionSpawnQueued { workspace: workspace.clone(), kind: *kind })
            }
            ArchcarRequest::SaveChatPaste { .. } => Some(ArchcarResponse::ChatPasteSaved {
                relative_path: ".context/archductor/7/paste-1.txt".to_owned(),
                label: "paste-1.txt".to_owned(),
            }),
            ArchcarRequest::SaveChatAttachment { label, .. } => Some(ArchcarResponse::ChatPasteSaved {
                relative_path: format!(".context/archductor/7/{label}"),
                label: label.clone(),
            }),
            ArchcarRequest::ListSkills => Some(ArchcarResponse::Skills {
                skills: vec![
                    skill("review", "Read the diff and say what is wrong with it"),
                    skill("release-notes", "Write the notes for a release"),
                ],
            }),
            ArchcarRequest::ListAgentProviders => Some(ArchcarResponse::AgentProviders {
                providers: vec![agent("codex", "Codex"), agent("claude", "Claude Code")],
            }),
            ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
                workspace: workspace.clone(),
                truncated: false,
                files: [
                    "README.md",
                    "crates/payments/src/retry.rs",
                    "crates/payments/src/retry_queue.rs",
                    "crates/payments/tests/retry.rs",
                    "docs/retries.md",
                ]
                .map(str::to_owned)
                .to_vec(),
            }),
            ArchcarRequest::GetChatUsage { thread_id } => Some(ArchcarResponse::ChatUsage {
                usage: ChatUsage {
                    thread_id: *thread_id,
                    context: inner.context_used.map(|(used_tokens, window_tokens)| ContextUsage {
                        used_tokens,
                        window_tokens,
                        percent: window_tokens
                            .and_then(|window| u8::try_from(used_tokens * 100 / window).ok()),
                        measured_at: 1,
                    }),
                    tokens: Some(UsageTokens {
                        input: 1_200,
                        cache_read: 640_000,
                        cache_write: None,
                        output: 9_300,
                        thinking: None,
                    }),
                    estimated_cost_micros: Some(1_840_000),
                    cost_complete: true,
                    tokens_complete: true,
                    cache_write_complete: true,
                },
            }),
            _ => None,
        }
    }
}
