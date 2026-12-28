//! A daemon that keeps Archductors the way the real one does: it answers
//! the list from what create, rename, pause and delete left behind.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::protocol::{
    AgentProviderSummary, ArchcarChatThread, ArchcarRequest, ArchcarResponse,
};
use archductor_core::archductor_actions::ArchductorAction;
use archductor_core::archductor_decisions::DecisionReply;
use archductor_core::archductors::{Archductor, ArchductorTarget, ArchductorTargetSpec};

use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, fixtures};

/// The open chats the fake serves: `(workspace, id, title, agent)`.
pub const CHATS: [(&str, i64, &str, &str); 4] = [
    ("sidebar-polish", 11, "Tighten the row height", "claude"),
    ("sidebar-polish", 12, "", "codex"),
    ("sidebar-polish", 13, "A terminal", "shell"),
    ("daemon-logs", 21, "Rotate the logs", "claude"),
];

const WHEN: &str = "1766400000";

#[derive(Clone)]
pub struct Served {
    list: Arc<Mutex<Vec<Archductor>>>,
    /// What the first Archductor did, newest first.
    actions: Arc<Mutex<Vec<ArchductorAction>>>,
}

impl Served {
    /// Serve the fixtures' Archductors, the chats above and two agents on
    /// `daemon`, and an empty chat for each Archductor.
    pub fn on(daemon: &FakeDaemon) -> Self {
        let served = Self {
            list: Arc::new(Mutex::new(fixtures::inventory().archductors)),
            actions: Arc::default(),
        };
        for archductor in served.list() {
            FakeChat::new(&archductor.workspace, archductor.thread_id).serve(daemon);
        }
        let answers = served.clone();
        daemon.respond(move |request| answers.answer(request));
        served
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Archductor>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the daemon holds now: what `archductor list` would print.
    pub fn list(&self) -> Vec<Archductor> {
        self.lock().clone()
    }

    pub fn get(&self, id: i64) -> Archductor {
        self.list()
            .into_iter()
            .find(|archductor| archductor.id == id)
            .expect("the Archductor exists")
    }

    /// Change one behind the app's back, as another window would.
    pub fn edit(&self, id: i64, edit: impl FnOnce(&mut Archductor)) {
        self.change(id, edit);
    }

    pub fn did(&self, actions: Vec<ArchductorAction>) {
        *self.actions.lock().unwrap_or_else(PoisonError::into_inner) = actions;
    }

    pub fn remove(&self, id: i64) {
        self.lock().retain(|held| held.id != id);
    }

    fn change(&self, id: i64, edit: impl FnOnce(&mut Archductor)) -> Option<ArchcarResponse> {
        let mut list = self.lock();
        let archductor = list.iter_mut().find(|archductor| archductor.id == id)?;
        edit(archductor);
        Some(ArchcarResponse::Archductor {
            archductor: archductor.clone(),
        })
    }

    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        match request {
            ArchcarRequest::ListArchductors {} => Some(ArchcarResponse::Archductors {
                archductors: self.list(),
            }),
            ArchcarRequest::ListArchductorActions { id, .. } => {
                Some(ArchcarResponse::ArchductorActions {
                    id: *id,
                    actions: self
                        .actions
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone(),
                })
            }
            ArchcarRequest::CreateArchductor {
                name,
                provider,
                targets,
                ..
            } => {
                let mut list = self.lock();
                let id = list.iter().map(|held| held.id).max().unwrap_or_default() + 1;
                let archductor = Archductor {
                    provider: provider.clone().unwrap_or_else(|| "claude".to_owned()),
                    ..fixtures::archductor(id, name, targets.iter().map(target).collect())
                };
                list.push(archductor.clone());
                Some(ArchcarResponse::Archductor { archductor })
            }
            ArchcarRequest::RenameArchductor { id, name } => {
                self.change(*id, |archductor| archductor.name.clone_from(name))
            }
            ArchcarRequest::SetArchductorTargets { id, targets } => {
                self.change(*id, |archductor| {
                    archductor.targets = targets.iter().map(target).collect();
                })
            }
            ArchcarRequest::SetArchductorWatchPaused { id, paused } => {
                self.change(*id, |archductor| archductor.watch_paused = *paused)
            }
            ArchcarRequest::ReplyToDecision { decision_id, reply } => {
                let of = self
                    .list()
                    .into_iter()
                    .find(|held| held.decisions.iter().any(|one| one.id == *decision_id));
                let Some(of) = of else {
                    return Some(ArchcarResponse::Error {
                        message: format!("decision {decision_id} is already answered"),
                    });
                };
                self.change(of.id, |archductor| {
                    if !matches!(reply, DecisionReply::Comment { .. }) {
                        archductor.decisions.retain(|one| one.id != *decision_id);
                    }
                })
            }
            ArchcarRequest::DeleteArchductor { id } => {
                let archductor = self.get(*id);
                self.lock().retain(|held| held.id != *id);
                Some(ArchcarResponse::Archductor { archductor })
            }
            ArchcarRequest::ListAgentProviders => Some(ArchcarResponse::AgentProviders {
                providers: vec![
                    agent("claude", "Claude Code", true),
                    agent("codex", "Codex", true),
                    agent("shell", "Terminal", false),
                ],
            }),
            ArchcarRequest::ListChatThreads { workspace }
                if !workspace.starts_with("archductor-") =>
            {
                Some(ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: CHATS
                        .iter()
                        .filter(|(owner, ..)| owner == workspace)
                        .map(|(_, id, title, provider)| thread(*id, title, provider))
                        .collect(),
                })
            }
            _ => None,
        }
    }
}

fn target(spec: &ArchductorTargetSpec) -> ArchductorTarget {
    match spec {
        ArchductorTargetSpec::Workspace { workspace } => ArchductorTarget::Workspace {
            workspace: workspace.clone(),
        },
        ArchductorTargetSpec::Chat { thread_id } => {
            let (workspace, _, title, _) = CHATS
                .iter()
                .find(|(_, id, ..)| id == thread_id)
                .expect("a chat the fake serves");
            ArchductorTarget::Chat {
                workspace: (*workspace).to_owned(),
                thread_id: *thread_id,
                title: (!title.is_empty()).then(|| (*title).to_owned()),
            }
        }
    }
}

fn agent(key: &str, name: &str, managed: bool) -> AgentProviderSummary {
    AgentProviderSummary {
        provider_key: key.to_owned(),
        display_name: name.to_owned(),
        default_command: key.to_owned(),
        launchable: true,
        managed,
        tier: "full".to_owned(),
        auth_guidance: String::new(),
    }
}

pub fn thread(id: i64, title: &str, provider: &str) -> ArchcarChatThread {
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
