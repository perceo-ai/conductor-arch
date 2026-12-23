//! How the fake daemon answers: it keeps what it is asked to keep.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::workspace_intel::{
    ContextBriefing, Summary, SummaryRefreshResult, SummaryRefreshState,
};

use super::store::{RUNNING, Store, WHEN, WORKSPACE, attachment, checkpoint, summary, todo};

impl Store {
    fn id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }

    fn spotlight_status(&self) -> ArchcarResponse {
        ArchcarResponse::SpotlightStatus {
            workspace: WORKSPACE.to_owned(),
            active: self.spotlight,
            status: None,
            started_at: None,
        }
    }

    fn refresh(&mut self) -> Option<ArchcarResponse> {
        let changed = self.refresh_changes;
        if changed {
            self.summary = Some(summary("Refreshed from the latest turn.", "archductor:refresh"));
        }
        let summary = self.summary.clone().unwrap_or_else(|| summary("", "archductor:refresh"));
        Some(ArchcarResponse::SummaryRefreshed {
            workspace: WORKSPACE.to_owned(),
            result: SummaryRefreshResult {
                summary,
                state: SummaryRefreshState {
                    id: 1,
                    workspace_id: 1,
                    scope_type: "workspace".to_owned(),
                    scope_id: 0,
                    source: String::new(),
                    evidence_hash: String::new(),
                    latest_message_id: None,
                    latest_provider_sequence: None,
                    last_refreshed_at: WHEN.to_owned(),
                },
                changed,
            },
        })
    }

    /// Answer the requests about lists: todos, checkpoints, context.
    pub(super) fn lists(&mut self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let workspace = WORKSPACE.to_owned();
        Some(match request {
            ArchcarRequest::ListTodos { .. } => ArchcarResponse::Todos {
                workspace,
                todos: self.todos.clone(),
            },
            ArchcarRequest::AddTodo { text, .. } => {
                let todo = todo(self.id(), text, "open", "user");
                self.todos.push(todo.clone());
                ArchcarResponse::TodoAdded { todo }
            }
            ArchcarRequest::ListCheckpoints { .. } => ArchcarResponse::Checkpoints {
                workspace,
                checkpoints: self.checkpoints.clone(),
            },
            ArchcarRequest::CreateCheckpoint { message, .. } => {
                let checkpoint = checkpoint(self.id(), message);
                self.checkpoints.insert(0, checkpoint.clone());
                ArchcarResponse::CheckpointSaved { checkpoint }
            }
            ArchcarRequest::CompareCheckpoint { checkpoint_id, .. } => ArchcarResponse::CheckpointDiff {
                workspace,
                checkpoint_id: *checkpoint_id,
                diff: self.diff.clone(),
                truncated: self.truncated,
            },
            ArchcarRequest::RestoreCheckpoint { checkpoint_id, .. } => {
                let checkpoint = self.checkpoints.iter().find(|have| have.id == *checkpoint_id)?;
                ArchcarResponse::CheckpointSaved {
                    checkpoint: checkpoint.clone(),
                }
            }
            ArchcarRequest::DeleteCheckpoint { checkpoint_id, .. } => {
                self.checkpoints.retain(|have| have.id != *checkpoint_id);
                ArchcarResponse::Ack
            }
            ArchcarRequest::ListWorkspaceTimeline { .. } => ArchcarResponse::WorkspaceTimeline {
                workspace,
                events: self.timeline.clone(),
            },
            ArchcarRequest::ListContextAttachments { .. } => ArchcarResponse::ContextAttachments {
                workspace,
                attachments: self.attachments.clone(),
            },
            ArchcarRequest::AddContextAttachment {
                kind,
                body_or_ref,
                pinned,
                ..
            } => {
                let attachment = attachment(self.id(), kind, body_or_ref, *pinned);
                self.attachments.push(attachment.clone());
                ArchcarResponse::ContextAttachmentAdded { attachment }
            }
            ArchcarRequest::RemoveContextAttachment { attachment_id, .. } => {
                self.attachments.retain(|have| have.id != *attachment_id);
                ArchcarResponse::ContextAttachmentRemoved {
                    attachment_id: *attachment_id,
                }
            }
            _ => return None,
        })
    }

    /// Answer the requests about what runs: scripts, spotlight, clean-up.
    pub(super) fn runtime(&mut self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let workspace = WORKSPACE.to_owned();
        Some(match request {
            ArchcarRequest::GetWorkspaceProcesses { .. } => ArchcarResponse::WorkspaceProcesses {
                workspace,
                text: self.processes.clone(),
            },
            ArchcarRequest::GetRunLog { .. } => ArchcarResponse::RunLog {
                workspace,
                log: self.log.clone(),
            },
            ArchcarRequest::GetWorkspaceRunScripts { .. } => ArchcarResponse::WorkspaceRunScripts {
                workspace,
                scripts: self.scripts.clone(),
            },
            ArchcarRequest::RunWorkspaceScript { .. } => {
                self.processes = self.processes.replace("Runs\n", &format!("Runs\n{RUNNING}"));
                ArchcarResponse::RunScriptStarted {
                    workspace,
                    pid: 4312,
                    log_path: "/state/run-4.log".to_owned(),
                }
            }
            ArchcarRequest::StopWorkspaceScript { .. } => {
                self.processes = self.processes.replace(RUNNING, &RUNNING.replace("running", "stopped"));
                ArchcarResponse::RunScriptStopped { workspace, pid: 4312 }
            }
            ArchcarRequest::GetSpotlightStatus { .. } => self.spotlight_status(),
            ArchcarRequest::StartSpotlight { .. } => {
                self.spotlight = true;
                self.spotlight_status()
            }
            ArchcarRequest::StopSpotlight { .. } => {
                self.spotlight = false;
                self.spotlight_status()
            }
            ArchcarRequest::RecoverWorkspaceLifecycleJobs => ArchcarResponse::WorkspaceLifecycleRecovery {
                recovered: 1,
                reconciled_processes: 2,
            },
            _ => return None,
        })
    }

    /// Answer the requests behind the Summary panel.
    pub(super) fn intel(&mut self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        let workspace = WORKSPACE.to_owned();
        Some(match request {
            ArchcarRequest::ListSummaries { .. } => ArchcarResponse::Summaries {
                workspace,
                summaries: self.summary.iter().cloned().collect(),
            },
            ArchcarRequest::SaveSummary {
                body_markdown,
                source_refs,
                ..
            } => {
                let saved = Summary {
                    source_refs: source_refs.clone(),
                    ..summary(body_markdown, "")
                };
                self.summary = Some(saved.clone());
                ArchcarResponse::SummarySaved { summary: saved }
            }
            ArchcarRequest::DraftSummary { .. } => ArchcarResponse::SummaryDraft {
                workspace,
                body_markdown: "Drafted from the branch: backoff added, tests pending.".to_owned(),
            },
            ArchcarRequest::RefreshSummary { .. } => return self.refresh(),
            ArchcarRequest::GetContextBriefing { thread_id, .. } => ArchcarResponse::ContextBriefing {
                briefing: ContextBriefing {
                    workspace,
                    thread_id: *thread_id,
                    body_markdown: self.briefing.clone(),
                    summary_ids: Vec::new(),
                    task_ids: Vec::new(),
                },
            },
            ArchcarRequest::ListTasks { .. } => ArchcarResponse::Tasks {
                workspace,
                tasks: self.tasks.clone(),
            },
            ArchcarRequest::UpdateTask { task_id, update, .. } => {
                let task = self.tasks.iter_mut().find(|have| have.id == *task_id)?;
                if let Some(status) = &update.status {
                    task.status.clone_from(status);
                }
                if let Some(reason) = &update.blocked_reason {
                    task.blocked_reason.clone_from(reason);
                }
                ArchcarResponse::TaskSaved { task: task.clone() }
            }
            ArchcarRequest::ListSessionOverlaps { .. } => ArchcarResponse::SessionOverlaps {
                workspace,
                overlaps: self.overlaps.clone(),
            },
            _ => return None,
        })
    }
}

