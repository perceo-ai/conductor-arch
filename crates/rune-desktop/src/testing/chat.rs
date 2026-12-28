//! A chat the fake daemon can serve: rows a test adds to as it goes, read
//! back through the same four requests the real daemon answers.
//!
//! ```text
//! let chat = FakeChat::conversation(fixtures::FIRST_WORKSPACE, 7, 3);
//! let harness = Harness::builder().daemon(chat.daemon()).route(..).start();
//! chat.agent("One more answer");
//! harness.emit(chat.updated());
//! ```

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::harness_contract::{
    InteractionOption, InteractionQuestion, ProviderInteractionKind, ProviderInteractionResolution,
};
use archductor_core::archcar::protocol::{
    ArchcarChatLiveSession, ArchcarChatSnapshot, ArchcarChatThread, ArchcarEvent,
    ArchcarProjectionItem, ArchcarRequest, ArchcarResponse, ArchcarTurnTiming,
};
use archductor_core::provider_interactions::{
    ProviderInteractionRecord, ProviderInteractionStatus,
};
use archductor_core::session_state::AgentSessionState;
use archductor_core::workspace::ChatMessageRecord;

use super::fixtures;
use crate::daemon::fake::FakeDaemon;

const WHEN: &str = "1766400000";

/// A complete projection item of render class `class`.
#[must_use]
pub fn item(id: &str, class: &str, body: &str) -> ArchcarProjectionItem {
    ArchcarProjectionItem {
        id: id.to_owned(),
        sequence: 0,
        render_class: class.to_owned(),
        role_label: String::new(),
        title: String::new(),
        body: body.to_owned(),
        status: "complete".to_owned(),
        stream_state: "complete".to_owned(),
        timeline_seq: Some(1),
        parent_id: None,
        background_agent: false,
        images: Vec::new(),
        origin: None,
        unread: false,
        exit_code: None,
        background_task: None,
    }
}

/// A pending ask of `kind` in chat `thread_id` of `workspace`.
#[must_use]
pub fn interaction(
    id: &str,
    workspace: &str,
    thread_id: i64,
    kind: ProviderInteractionKind,
    title: &str,
    detail: &str,
) -> ProviderInteractionRecord {
    ProviderInteractionRecord {
        id: id.to_owned(),
        provider_key: "claude".to_owned(),
        workspace: workspace.to_owned(),
        thread_id,
        session_id: thread_id + 1_000,
        native_session_id: None,
        native_id: id.to_owned(),
        kind,
        title: title.to_owned(),
        detail: detail.to_owned(),
        questions: Vec::new(),
        auto_resolution_ms: None,
        plan_path: None,
        native_request: ().into(),
        request_fingerprint: id.to_owned(),
        status: ProviderInteractionStatus::Pending,
        resolution: None,
        native_response: None,
        error: None,
        created_at: WHEN.to_owned(),
        resolved_at: None,
        consumed_at: None,
    }
}

/// A question with the given option labels, each described as "About
/// <label>".
#[must_use]
pub fn question(id: &str, text: &str, options: &[&str]) -> InteractionQuestion {
    InteractionQuestion {
        id: id.to_owned(),
        header: String::new(),
        question: text.to_owned(),
        options: options
            .iter()
            .map(|label| InteractionOption {
                label: (*label).to_owned(),
                description: format!("About {label}"),
            })
            .collect(),
        allow_other: false,
        multi_select: false,
    }
}

struct Inner {
    workspace: String,
    thread_id: i64,
    items: Vec<ArchcarProjectionItem>,
    turns: Vec<ArchcarTurnTiming>,
    messages: Vec<ChatMessageRecord>,
    session: Option<ArchcarChatLiveSession>,
    /// Asks waiting for an answer.
    asks: Vec<ProviderInteractionRecord>,
    /// Every answer given, in order.
    answers: Vec<(String, ProviderInteractionResolution)>,
    /// When set, answers are refused with this reason.
    refusal: Option<String>,
    /// How many subagents the daemon says are still at work.
    subagents: usize,
}

/// Cheap to clone; clones share one chat.
#[derive(Clone)]
pub struct FakeChat {
    inner: Arc<Mutex<Inner>>,
}

impl FakeChat {
    /// An empty chat `thread_id` in `workspace`.
    #[must_use]
    pub fn new(workspace: &str, thread_id: i64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                workspace: workspace.to_owned(),
                thread_id,
                items: Vec::new(),
                turns: Vec::new(),
                messages: Vec::new(),
                session: None,
                asks: Vec::new(),
                answers: Vec::new(),
                refusal: None,
                subagents: 0,
            })),
        }
    }

    /// A chat of `turns` turns: a question, a thought, two tool calls and
    /// an answer each.
    #[must_use]
    pub fn conversation(workspace: &str, thread_id: i64, turns: usize) -> Self {
        let chat = Self::new(workspace, thread_id);
        for turn in 1..=turns {
            chat.user(&format!(
                "Question {turn}: why does the retry queue stall after a deploy?"
            ));
            chat.push("reasoning_card", "", &format!(
                "Turn {turn}. The queue drains on a timer, so a deploy that resets the timer would look like a stall."
            ));
            chat.push("command_card", "rg -n retry_queue crates/", "");
            chat.push("file_card", "crates/payments/src/retry.rs", "");
            chat.agent(&format!(
                "Answer {turn}. The timer is rebuilt on every deploy and starts from zero, so anything queued in the last interval waits a full interval again. Persisting the next fire time fixes it; the change is twelve lines in retry.rs."
            ));
            chat.took(72_000);
        }
        chat
    }

    /// The fixture inventory with this chat served on top.
    #[must_use]
    pub fn daemon(&self) -> FakeDaemon {
        let daemon = FakeDaemon::with_inventory(fixtures::inventory());
        self.serve(&daemon);
        daemon
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn thread_id(&self) -> i64 {
        self.lock().thread_id
    }

    /// How many top-level rows the chat has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Add a row of render class `class`. Its id is `item-<n>`, counting
    /// from one.
    pub fn push(&self, class: &str, title: &str, body: &str) {
        let mut inner = self.lock();
        let id = format!("item-{}", inner.items.len() + 1);
        let sequence = u64::try_from(inner.items.len() + 1).unwrap_or(u64::MAX);
        inner.items.push(ArchcarProjectionItem {
            title: title.to_owned(),
            sequence,
            timeline_seq: i64::try_from(sequence).ok(),
            ..item(&id, class, body)
        });
    }

    /// Add `item` as given: a row with a status, a parent or images, which
    /// [`Self::push`] cannot say. Its sequence is set to its place.
    pub fn push_item(&self, item: ArchcarProjectionItem) {
        let mut inner = self.lock();
        let sequence = u64::try_from(inner.items.len() + 1).unwrap_or(u64::MAX);
        inner.items.push(ArchcarProjectionItem { sequence, ..item });
    }

    /// Row `id` now stands at `status`.
    pub fn set_status(&self, id: &str, status: &str) {
        for item in self.lock().items.iter_mut().filter(|item| item.id == id) {
            status.clone_into(&mut item.status);
        }
    }

    /// The reader says `text`.
    pub fn user(&self, text: &str) {
        {
            let mut inner = self.lock();
            let id = i64::try_from(inner.messages.len() + 1).unwrap_or(i64::MAX);
            let thread_id = inner.thread_id;
            inner.messages.push(ChatMessageRecord {
                id,
                thread_id,
                role: "user".to_owned(),
                content: text.to_owned(),
                source: "desktop".to_owned(),
                timeline_seq: Some(id),
                created_at: WHEN.to_owned(),
                updated_at: WHEN.to_owned(),
            });
        }
        self.push("user_chat", "", text);
    }

    /// The agent answers `text`.
    pub fn agent(&self, text: &str) {
        self.push("assistant_chat", "", text);
    }

    /// The turn that ends with the newest row took `duration_ms`.
    pub fn took(&self, duration_ms: u64) {
        let mut inner = self.lock();
        let ended_seq = i64::try_from(inner.items.len()).unwrap_or(i64::MAX);
        inner.turns.push(ArchcarTurnTiming {
            ended_seq,
            duration_ms,
            ended_at_ms: None,
            model: None,
        });
    }

    /// The turn timed last ended at `ended_at_ms`, on `model`.
    pub fn worked(&self, ended_at_ms: i64, model: Option<&str>) {
        if let Some(turn) = self.lock().turns.last_mut() {
            turn.ended_at_ms = Some(ended_at_ms);
            turn.model = model.map(str::to_owned);
        }
    }

    /// The agent's session, or `None` for no session.
    pub fn set_session(&self, session: Option<(AgentSessionState, bool)>) {
        let session_id = self.session_id();
        self.set_session_as(session_id, session);
    }

    /// The id of the session [`Self::set_session`] sets.
    #[must_use]
    pub fn session_id(&self) -> i64 {
        self.lock().thread_id + 1_000
    }

    /// The same for a session of another id, such as the one after a restart.
    pub fn set_session_as(&self, session_id: i64, session: Option<(AgentSessionState, bool)>) {
        let mut inner = self.lock();
        inner.session = session.map(|(runtime_state, ready)| ArchcarChatLiveSession {
            session_id,
            status: "running".to_owned(),
            runtime_state,
            ready,
            capabilities: None,
        });
    }

    /// How many subagents the daemon reports as still at work in the chat.
    pub fn set_active_subagents(&self, count: usize) {
        self.lock().subagents = count;
    }

    /// The agent asks something. Returns the event the daemon sends.
    #[must_use]
    pub fn ask(&self, record: ProviderInteractionRecord) -> ArchcarEvent {
        self.lock().asks.push(record.clone());
        ArchcarEvent::ProviderInteractionRequested {
            interaction: record,
        }
    }

    /// Every answer the app has sent, as `(ask id, answer)`.
    #[must_use]
    pub fn answers(&self) -> Vec<(String, ProviderInteractionResolution)> {
        self.lock().answers.clone()
    }

    /// Refuse every answer from now on, saying `reason`.
    pub fn refuse_answers(&self, reason: &str) {
        self.lock().refusal = Some(reason.to_owned());
    }

    /// The event the daemon sends when this chat's rows change.
    #[must_use]
    pub fn updated(&self) -> ArchcarEvent {
        ArchcarEvent::SessionMessagesUpdated {
            thread_id: self.thread_id(),
        }
    }

    /// How many times `daemon` has been asked for this chat's rows.
    #[must_use]
    pub fn reads(&self, daemon: &FakeDaemon) -> usize {
        let mine = self.thread_id();
        daemon
            .requests()
            .iter()
            .filter(|request| {
                matches!(request, ArchcarRequest::GetChatProjection { thread_id, .. } if *thread_id == mine)
            })
            .count()
    }

    /// Answer this chat's requests on `daemon`.
    pub fn serve(&self, daemon: &FakeDaemon) {
        let chat = self.clone();
        daemon.respond(move |request| chat.answer(request));
    }

    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let mut inner = self.lock();
        let mine = inner.thread_id;
        match request {
            ArchcarRequest::ListChatThreads { workspace } if *workspace == inner.workspace => {
                Some(ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: vec![ArchcarChatThread {
                        id: mine,
                        provider: "claude".to_owned(),
                        title: "Retry queue".to_owned(),
                        status: "open".to_owned(),
                        model: None,
                        effort_mode: None,
                        fast_mode: false,
                        updated_at: WHEN.to_owned(),
                        archived_at: None,
                    }],
                })
            }
            ArchcarRequest::GetChatSnapshot { thread_id, .. } if *thread_id == mine => {
                Some(ArchcarResponse::ChatSnapshot {
                    snapshot: ArchcarChatSnapshot {
                        thread_id: mine,
                        messages: inner.messages.clone(),
                        events: Vec::new(),
                        provider_events: Vec::new(),
                        queued_inputs: Vec::new(),
                        live_session: inner.session.clone(),
                        approval_mode: None,
                    },
                })
            }
            ArchcarRequest::GetChatProjection { thread_id, limit } if *thread_id == mine => {
                let total = inner.items.len();
                let from = total.saturating_sub(limit.unwrap_or(total));
                let items: Vec<_> = inner.items.iter().skip(from).cloned().collect();
                let leading_user_turn = from > 0
                    && items
                        .first()
                        .is_some_and(|first| first.render_class != "user_chat");
                let nested = inner
                    .items
                    .iter()
                    .filter(|item| item.parent_id.is_some())
                    .count();
                Some(ArchcarResponse::ChatProjection {
                    thread_id: mine,
                    items,
                    total_top_level: total - nested,
                    active_subagent_count: inner.subagents,
                    leading_user_turn,
                    turns: inner.turns.clone(),
                })
            }
            ArchcarRequest::ListProviderInteractions {
                thread_id: Some(thread_id),
                ..
            } if *thread_id == mine => Some(ArchcarResponse::ProviderInteractions {
                interactions: inner.asks.clone(),
            }),
            ArchcarRequest::ResolveProviderInteraction {
                interaction_id,
                resolution,
            } => {
                let at = inner
                    .asks
                    .iter()
                    .position(|ask| ask.id == *interaction_id)?;
                if let Some(message) = inner.refusal.clone() {
                    return Some(ArchcarResponse::Error { message });
                }
                let mut interaction = inner.asks.remove(at);
                interaction.resolution = Some(resolution.clone());
                inner
                    .answers
                    .push((interaction_id.clone(), resolution.clone()));
                Some(ArchcarResponse::ProviderInteraction { interaction })
            }
            ArchcarRequest::GetChatPlan { thread_id } if *thread_id == mine => {
                Some(ArchcarResponse::ChatPlan {
                    thread_id: mine,
                    plan_mode: false,
                    plan_path: None,
                    plan_markdown: None,
                })
            }
            _ => None,
        }
    }
}
