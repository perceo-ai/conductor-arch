//! What a connection below `full` access is allowed to see.
//!
//! Replies and events for guests are *rebuilt*, field by field, from the
//! short shapes here — ids, names, status, counts and timestamps — rather
//! than filtered down from the full reply. A field that is not copied here
//! cannot leak, however the full reply grows later. No free text written by
//! an agent or a person, no prompts, plans, commands or summaries, no
//! filesystem paths beyond the repository and workspace names, and no URLs
//! that can carry credentials (a git remote URL stores them inline).
//!
//! Redaction (`crate::redaction`) still runs on the serialized result as a
//! second layer; this module is the protection.

use super::access::AccessLevel;
use super::protocol::{ArchcarEvent, ArchcarResponse};
use crate::workspace_start::WorkspacePreparing;

/// The one error text a sub-`full` connection sees in place of a failure's
/// detail. Details can name files and accounts; they belong in the log.
pub const GUEST_ERROR_TEXT: &str =
    "the request failed; details are in the daemon log, readable with full access";

/// Rebuild a reply for a sub-`full` connection. Replies whose shape is not
/// explicitly rebuilt here answer an error instead — default-deny at the
/// reply layer, mirroring the request classification.
pub fn guest_response(response: ArchcarResponse, access: AccessLevel) -> ArchcarResponse {
    if access.allows(AccessLevel::Full) {
        return response;
    }
    match response {
        ArchcarResponse::Ack => ArchcarResponse::Ack,
        // Errors are daemon-written but can embed filesystem paths (an
        // unopenable database names its file, and the path carries the
        // account name), so a guest gets fixed text. The detail stays in
        // the daemon log, where the operator reads it.
        ArchcarResponse::Error { .. } => ArchcarResponse::Error {
            message: GUEST_ERROR_TEXT.to_owned(),
        },
        ArchcarResponse::Workspaces { workspaces } => ArchcarResponse::Workspaces {
            workspaces: workspaces.into_iter().map(guest_workspace).collect(),
        },
        ArchcarResponse::Repositories {
            repositories,
            daemon_self_id,
        } => ArchcarResponse::Repositories {
            repositories: repositories.into_iter().map(guest_repository).collect(),
            daemon_self_id,
        },
        ArchcarResponse::SessionStatus {
            session_id,
            status,
            runtime_state,
            ready,
            pending_interactions,
            capabilities,
        } => ArchcarResponse::SessionStatus {
            session_id,
            status,
            runtime_state,
            ready,
            pending_interactions,
            capabilities,
        },
        // All counts and statuses already; rebuilt explicitly so a text
        // field added later is not inherited.
        ArchcarResponse::ChecksSummary { workspace, summary } => {
            ArchcarResponse::ChecksSummary { workspace, summary }
        }
        ArchcarResponse::UpdateStatus { mut status } => {
            // The binary's filesystem path and the channel's upgrade command
            // are operator material, not guest material.
            status.binary_path = String::new();
            status.guidance = None;
            ArchcarResponse::UpdateStatus { status }
        }
        ArchcarResponse::KeepAwakeStatus { status } => {
            let crate::keep_awake::KeepAwakeStatus {
                enabled,
                supported,
                held,
                since,
                workspaces,
                reason,
                battery_percent,
            } = status;
            ArchcarResponse::KeepAwakeStatus {
                status: crate::keep_awake::KeepAwakeStatus {
                    enabled,
                    supported,
                    held,
                    since,
                    workspaces,
                    reason,
                    battery_percent,
                },
            }
        }
        ArchcarResponse::ServiceStatus { mut status } => {
            status.unit_path = None;
            status.listen = None;
            status.path = None;
            status.warnings = Vec::new();
            status.detail = String::new();
            ArchcarResponse::ServiceStatus { status }
        }
        ArchcarResponse::TodoAdded { mut todo } => {
            // The caller knows what they wrote; the reply confirms with ids
            // and timestamps only.
            todo.text = String::new();
            ArchcarResponse::TodoAdded { todo }
        }
        ArchcarResponse::ReviewCommentAdded { mut comment } => {
            comment.body = String::new();
            comment.file_path = String::new();
            ArchcarResponse::ReviewCommentAdded { comment }
        }
        // Any other reply shape has no guest form. Reaching this arm means a
        // request was allowlisted without teaching this module its reply.
        _ => ArchcarResponse::Error {
            message: "this reply is not available below full access".to_owned(),
        },
    }
}

/// The events a sub-`full` subscriber receives, rebuilt. Everything else —
/// provider interactions (plans, proposed commands), background tasks
/// (prompts), session errors (arbitrary text), renames (titles) — is not
/// sent at all.
pub fn guest_event(event: &ArchcarEvent, access: AccessLevel) -> Option<ArchcarEvent> {
    if access.allows(AccessLevel::Full) {
        return Some(event.clone());
    }
    match event {
        ArchcarEvent::SessionSpawnQueued { workspace, kind } => {
            Some(ArchcarEvent::SessionSpawnQueued {
                workspace: workspace.clone(),
                kind: *kind,
            })
        }
        ArchcarEvent::SessionStarted {
            session_id,
            thread_id,
            workspace,
            kind,
            pid,
            replayed,
            ready,
            runtime_state,
        } => Some(ArchcarEvent::SessionStarted {
            session_id: *session_id,
            thread_id: *thread_id,
            workspace: workspace.clone(),
            kind: *kind,
            pid: *pid,
            replayed: *replayed,
            ready: *ready,
            runtime_state: *runtime_state,
        }),
        ArchcarEvent::SessionReady {
            session_id,
            thread_id,
        } => Some(ArchcarEvent::SessionReady {
            session_id: *session_id,
            thread_id: *thread_id,
        }),
        ArchcarEvent::TurnCompleted {
            session_id,
            thread_id,
            status,
            duration_ms,
        } => Some(ArchcarEvent::TurnCompleted {
            session_id: *session_id,
            thread_id: *thread_id,
            status: status.clone(),
            duration_ms: *duration_ms,
        }),
        ArchcarEvent::SessionExited {
            session_id,
            exit_code,
        } => Some(ArchcarEvent::SessionExited {
            session_id: *session_id,
            exit_code: *exit_code,
        }),
        ArchcarEvent::WorkspaceGitChanged { workspace } => {
            Some(ArchcarEvent::WorkspaceGitChanged {
                workspace: workspace.clone(),
            })
        }
        ArchcarEvent::InventoryChanged {
            scope,
            workspace,
            repository,
        } => Some(ArchcarEvent::InventoryChanged {
            scope: scope.clone(),
            workspace: workspace.clone(),
            repository: repository.clone(),
        }),
        // Not sent below full. Named rather than wildcarded, so a new event
        // variant fails to compile until someone decides its guest fate.
        ArchcarEvent::SessionCapabilitiesChanged { .. }
        | ArchcarEvent::SessionScreenUpdated { .. }
        | ArchcarEvent::SessionMessagesUpdated { .. }
        | ArchcarEvent::ChatQueueUpdated { .. }
        | ArchcarEvent::ChatPlanUpdated { .. }
        | ArchcarEvent::ChatStopChanged { .. }
        | ArchcarEvent::ChatUsageChanged { .. }
        | ArchcarEvent::SessionError { .. }
        | ArchcarEvent::ProviderInteractionRequested { .. }
        | ArchcarEvent::ProviderInteractionResolved { .. }
        | ArchcarEvent::BackgroundTaskUpdated { .. }
        | ArchcarEvent::ShipRunChanged { .. }
        | ArchcarEvent::SchedulesChanged {}
        | ArchcarEvent::SchedulePausedItself { .. }
        | ArchcarEvent::SummaryUpdated { .. }
        | ArchcarEvent::TaskUpdated { .. }
        | ArchcarEvent::WorkspaceRenamed { .. }
        | ArchcarEvent::ChatThreadRenamed { .. }
        | ArchcarEvent::ArchductorsChanged {}
        | ArchcarEvent::ReviewCommentsChanged { .. }
        | ArchcarEvent::DecisionAsked { .. } => None,
    }
}

/// A workspace as a guest sees it: names, branches, status, counts, PR
/// state. The worktree path is withheld. Every field is written out — no
/// `..` update syntax — so a field added to the summary later fails to
/// compile here until someone decides its guest fate.
fn guest_workspace(
    workspace: super::protocol::ArchcarWorkspaceSummary,
) -> super::protocol::ArchcarWorkspaceSummary {
    super::protocol::ArchcarWorkspaceSummary {
        id: workspace.id,
        name: workspace.name,
        repository_name: workspace.repository_name,
        path: String::new(),
        branch: workspace.branch,
        base_ref: workspace.base_ref,
        status: workspace.status,
        open_todos: workspace.open_todos,
        open_tasks: workspace.open_tasks,
        blocked_tasks: workspace.blocked_tasks,
        active_sessions: workspace.active_sessions,
        awaiting_input: workspace.awaiting_input,
        // Which chat, and whether it is a question or a plan: a status, with
        // none of the ask's words in it.
        waiting: workspace.waiting,
        run_running: workspace.run_running,
        // How far it is, without the reason it failed: that can name files.
        preparing: workspace.preparing.map(|preparing| match preparing {
            WorkspacePreparing::Creating => WorkspacePreparing::Creating,
            WorkspacePreparing::SettingUp => WorkspacePreparing::SettingUp,
            WorkspacePreparing::Failed { has_files, .. } => WorkspacePreparing::Failed {
                reason: None,
                has_files,
            },
        }),
        changed_files: workspace.changed_files,
        diff_additions: workspace.diff_additions,
        diff_deletions: workspace.diff_deletions,
        pull_request_number: workspace.pull_request_number,
        pull_request_state: workspace.pull_request_state,
        pull_request_checks: workspace.pull_request_checks,
        pull_request_check_counts: workspace.pull_request_check_counts,
        pull_request_url: workspace.pull_request_url,
        branch_ahead: workspace.branch_ahead,
        branch_behind: workspace.branch_behind,
        updated_at: workspace.updated_at,
    }
}

/// A repository as a guest sees it: name, branch names and counts. The
/// filesystem root is a path; the remote URL can embed credentials. Fields
/// written out for the same reason as [`guest_workspace`].
fn guest_repository(
    repository: super::protocol::ArchcarRepositorySummary,
) -> super::protocol::ArchcarRepositorySummary {
    super::protocol::ArchcarRepositorySummary {
        id: repository.id,
        name: repository.name,
        root_path: String::new(),
        default_branch: repository.default_branch,
        remote_name: repository.remote_name,
        remote_url: None,
        github_repository: None,
        active_workspaces: repository.active_workspaces,
        total_workspaces: repository.total_workspaces,
    }
}
