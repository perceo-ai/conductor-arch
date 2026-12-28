//! The chat tabs, driven through the harness against a fake daemon that
//! keeps a workspace's chats the way the real one does.

mod at_work;
mod background;
mod closed;
mod covered;
mod intro;
mod parity;
mod strip;
mod unread;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::protocol::{
    ArchcarChatLiveSession, ArchcarChatSnapshot, ArchcarChatThread, ArchcarChatTranscriptMessage,
    ArchcarChatTranscriptSummary, ArchcarContextPlan, ArchcarEvent, ArchcarInputKind,
    ArchcarRequest, ArchcarResponse, QueuedArchcarInput,
};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;
use archductor_core::workspace_intel::Summary;

use super::model;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::Route;
use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, Harness, HarnessBuilder, fixtures};

/// The first fixture workspace, which every test here opens.
pub const WORKSPACE: WorkspaceId = WorkspaceId(1);
/// The chat with a conversation in it.
pub const TALKED: i64 = 7;
/// The id the daemon gives the next chat it makes.
pub const NEXT: i64 = 40;
const WHEN: &str = "1766400000";

pub fn thread(id: i64, title: &str) -> ArchcarChatThread {
    ArchcarChatThread {
        id,
        provider: "claude".to_owned(),
        title: title.to_owned(),
        status: "open".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: WHEN.to_owned(),
        archived_at: None,
    }
}

/// A workspace's chats, as the daemon keeps them. Clones share one list.
#[derive(Clone)]
pub struct Chats {
    threads: Arc<Mutex<Vec<ArchcarChatThread>>>,
}

impl Chats {
    fn lock(&self) -> MutexGuard<'_, Vec<ArchcarChatThread>> {
        self.threads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The ids of the open chats, in order.
    pub fn open(&self) -> Vec<i64> {
        let threads = self.lock();
        let open = threads.iter().filter(|thread| thread.status != "closed");
        open.map(|thread| thread.id).collect()
    }

    fn set_status(&self, id: i64, status: &str) -> ArchcarResponse {
        for thread in self.lock().iter_mut().filter(|thread| thread.id == id) {
            status.clone_into(&mut thread.status);
            thread.archived_at = (status == "closed").then(|| WHEN.to_owned());
        }
        ArchcarResponse::Ack
    }

    fn make(&self, title: &str, provider: &str) -> ArchcarChatThread {
        let mut threads = self.lock();
        let id = threads.iter().map(|thread| thread.id + 1).max().unwrap_or(0).max(NEXT);
        let made = ArchcarChatThread {
            provider: provider.to_owned(),
            ..thread(id, title)
        };
        threads.push(made.clone());
        made
    }

    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let mine = fixtures::FIRST_WORKSPACE;
        match request {
            ArchcarRequest::ListChatThreads { workspace } if workspace == mine => {
                Some(ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: self.lock().clone(),
                })
            }
            ArchcarRequest::ListClosedChatThreads { workspace } if workspace == mine => {
                let threads = self.lock();
                let closed = threads.iter().filter(|thread| thread.status == "closed");
                Some(ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: closed.cloned().collect(),
                })
            }
            ArchcarRequest::CreateChatThread {
                workspace,
                provider,
                title,
            } if workspace == mine => Some(ArchcarResponse::ChatThreadCreated {
                thread: self.make(title, provider),
            }),
            ArchcarRequest::CloseChatThread { thread_id } => {
                Some(self.set_status(*thread_id, "closed"))
            }
            ArchcarRequest::ReopenChatThread { thread_id } => {
                Some(self.set_status(*thread_id, "open"))
            }
            ArchcarRequest::ForkChatThread { new_workspace, .. } => {
                Some(ArchcarResponse::ChatThreadForked {
                    thread: self.make("Retry queue (fork)", "claude"),
                    workspace: mine.to_owned(),
                    created_workspace: new_workspace.is_some(),
                    copied_messages: 4,
                })
            }
            _ => None,
        }
    }
}

/// What the workspace offers a new chat.
fn sources(request: &ArchcarRequest) -> Option<ArchcarResponse> {
    match request {
        ArchcarRequest::ListChatTranscripts { workspace, .. } => {
            Some(ArchcarResponse::ChatTranscripts {
                workspace: workspace.clone(),
                transcripts: vec![ArchcarChatTranscriptSummary {
                    thread_id: TALKED,
                    title: "Retry queue".to_owned(),
                    provider: "claude".to_owned(),
                    message_count: 6,
                    updated_at: WHEN.to_owned(),
                }],
            })
        }
        ArchcarRequest::GetChatTranscript { thread_id } => Some(ArchcarResponse::ChatTranscript {
            thread_id: *thread_id,
            title: "Retry queue".to_owned(),
            messages: vec![
                said("user", "Why does the retry queue stall?"),
                said("agent", "The timer is rebuilt on every deploy."),
            ],
        }),
        ArchcarRequest::ListContextPlans { workspace } => Some(ArchcarResponse::ContextPlans {
            workspace: workspace.clone(),
            plans: vec![ArchcarContextPlan {
                name: "persist-timer.md".to_owned(),
                path: ".context/plans/persist-timer.md".to_owned(),
                title: "Persist the retry timer".to_owned(),
            }],
        }),
        ArchcarRequest::ReadWorkspaceFile { workspace, path } => {
            Some(ArchcarResponse::WorkspaceFileContent {
                workspace: workspace.clone(),
                path: path.clone(),
                content: "1. Store the next fire time.\n2. Read it on start.\n".to_owned(),
            })
        }
        ArchcarRequest::ListSummaries { workspace } => Some(ArchcarResponse::Summaries {
            workspace: workspace.clone(),
            summaries: vec![Summary {
                id: 3,
                workspace_id: WORKSPACE.0,
                scope_type: "workspace".to_owned(),
                scope_id: WORKSPACE.0,
                body_markdown: "## Where the retry work stands\nThe fix is written.".to_owned(),
                source_refs: Vec::new(),
                created_at: WHEN.to_owned(),
                updated_at: WHEN.to_owned(),
            }],
        }),
        _ => None,
    }
}

fn said(role: &str, content: &str) -> ArchcarChatTranscriptMessage {
    ArchcarChatTranscriptMessage {
        role: role.to_owned(),
        content: content.to_owned(),
        created_at: WHEN.to_owned(),
    }
}

/// A daemon whose first workspace has `threads`. Chat [`TALKED`] has a
/// conversation in it; every other chat, and the next few the daemon makes,
/// is empty.
pub fn daemon(threads: Vec<ArchcarChatThread>) -> (FakeDaemon, Chats) {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let ids = threads.iter().map(|thread| thread.id).chain(NEXT..NEXT + 4);
    for id in ids.filter(|id| *id != TALKED) {
        FakeChat::new(fixtures::FIRST_WORKSPACE, id).serve(&daemon);
    }
    FakeChat::conversation(fixtures::FIRST_WORKSPACE, TALKED, 2).serve(&daemon);
    daemon.respond(sources);
    let chats = Chats {
        threads: Arc::new(Mutex::new(threads)),
    };
    // Asked first, so the list of chats is this one and not a `FakeChat`'s.
    let served = chats.clone();
    daemon.respond(move |request| served.answer(request));
    (daemon, chats)
}

pub fn open_in(builder: HarnessBuilder, threads: Vec<ArchcarChatThread>) -> (Harness, Chats) {
    let (daemon, chats) = daemon(threads);
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let harness = builder
        .daemon(daemon)
        .route(Route::Workspace { name })
        .start();
    (harness, chats)
}

pub fn open(threads: Vec<ArchcarChatThread>) -> (Harness, Chats) {
    open_in(Harness::builder(), threads)
}

/// The chat the first workspace's pane is on.
pub fn shown(harness: &Harness) -> Option<i64> {
    model::selected(harness.state(), WORKSPACE).map(|chat| chat.id.0)
}

pub fn tab(id: i64) -> String {
    model::tab_key(ChatId(id))
}

/// How many requests the app has sent that `wanted` picks out.
pub fn sent(harness: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    let requests = harness.daemon.requests();
    requests.iter().filter(|request| wanted(request)).count()
}

/// From now on chat `id` has an agent at work and `queued` messages waiting.
pub fn set_working(harness: &Harness, id: i64, queued: i64) {
    harness.daemon.respond(move |request| match request {
        ArchcarRequest::GetChatSnapshot { thread_id, .. } if *thread_id == id => {
            Some(ArchcarResponse::ChatSnapshot {
                snapshot: ArchcarChatSnapshot {
                    thread_id: id,
                    messages: Vec::new(),
                    events: Vec::new(),
                    provider_events: Vec::new(),
                    queued_inputs: (1..=queued)
                        .map(|n| QueuedArchcarInput {
                            id: n,
                            thread_id: id,
                            input: format!("Queued message {n}"),
                            visible_input: None,
                            kind: ArchcarInputKind::User,
                            session_kind: SessionKind::new("claude"),
                            created_at: WHEN.to_owned(),
                            updated_at: WHEN.to_owned(),
                            editing_until: None,
                        })
                        .collect(),
                    live_session: Some(ArchcarChatLiveSession {
                        session_id: id + 1_000,
                        status: "running".to_owned(),
                        runtime_state: AgentSessionState::Running,
                        ready: false,
                        capabilities: None,
                    }),
                    approval_mode: None,
                },
            })
        }
        _ => None,
    });
}

/// Chat `id`, which the app has not opened, works through a turn and stops:
/// the daemon says so, and the app reads the chat to see that it finished.
pub fn finish_unread(harness: &mut Harness, chats: &Chats, id: i64) {
    let chat = start_turn(harness, chats, id);
    finish_turn(harness, &chat, id);
}

/// Chat `id`'s agent starts a turn, as the daemon announces it.
pub fn start_turn(harness: &mut Harness, chats: &Chats, id: i64) -> FakeChat {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, id);
    chat.serve(&harness.daemon);
    // Asked first again, so the list of chats stays this fixture's.
    let served = chats.clone();
    harness.daemon.respond(move |request| served.answer(request));
    chat.set_session(Some((AgentSessionState::Running, false)));
    harness.emit(ArchcarEvent::SessionStarted {
        session_id: id + 1_000,
        thread_id: id,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed: false,
        ready: false,
        runtime_state: None,
    });
    harness.settle();
    chat
}

/// The turn [`start_turn`] began ends with an answer.
pub fn finish_turn(harness: &mut Harness, chat: &FakeChat, id: i64) {
    chat.agent("Done.");
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    harness.emit(ArchcarEvent::TurnCompleted {
        session_id: id + 1_000,
        thread_id: id,
        status: Some("completed".to_owned()),
        duration_ms: None,
    });
    harness.settle();
}

mod refusals;
