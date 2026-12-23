//! The source's half: what is read from it, stopping its sessions,
//! publishing its branch, and archiving the workspace once it has moved.

use crate::archcar::protocol::{
    ArchcarChatThread, ArchcarChatTranscriptMessage, ArchcarRequest, ArchcarResponse,
    ArchcarWorkspaceSummary, WorkspaceChangeScope,
};

use super::error::{LiveSession, NOTHING_TO_COMMIT};
use super::{session_is_terminal, Endpoint, Event, Observer, Result, TransferError};

/// A chat on the source that a move has to account for, with the session
/// holding it if one is live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chat {
    pub thread_id: i64,
    pub provider: String,
    pub title: String,
    pub updated_at: String,
    pub live_session: Option<i64>,
}

pub(super) fn find_workspace(
    source: &Endpoint<'_>,
    workspace: &str,
) -> Result<ArchcarWorkspaceSummary> {
    match source.ask(ArchcarRequest::ListWorkspaces)? {
        ArchcarResponse::Workspaces { workspaces } => workspaces
            .into_iter()
            .find(|candidate| candidate.name == workspace)
            .ok_or_else(|| TransferError::WorkspaceNotFound {
                workspace: workspace.to_owned(),
                machine: source.label.clone(),
            }),
        ArchcarResponse::Error { message } => Err(source.refused(message)),
        other => Err(TransferError::unexpected("listing workspaces", &other)),
    }
}

/// The repository's git remote: the one thing both machines can match on.
pub(super) fn repository_url(
    source: &Endpoint<'_>,
    repository_name: &str,
    moving: bool,
) -> Result<String> {
    match source.ask(ArchcarRequest::ListRepositories)? {
        ArchcarResponse::Repositories { repositories, .. } => repositories
            .into_iter()
            .find(|repo| repo.name == repository_name)
            .and_then(|repo| repo.remote_url)
            .ok_or_else(|| TransferError::NoRemoteUrl {
                repository: repository_name.to_owned(),
                machine: source.label.clone(),
                moving,
            }),
        ArchcarResponse::Error { message } => Err(source.refused(message)),
        other => Err(TransferError::unexpected("listing repositories", &other)),
    }
}

pub(super) fn transcript(
    source: &Endpoint<'_>,
    thread_id: i64,
) -> Result<(Vec<ArchcarChatTranscriptMessage>, String)> {
    match source.ask(ArchcarRequest::GetChatTranscript { thread_id })? {
        ArchcarResponse::ChatTranscript {
            title, messages, ..
        } => Ok((messages, title)),
        ArchcarResponse::Error { message } => Err(source.refused(message)),
        other => Err(TransferError::unexpected("reading the chat", &other)),
    }
}

fn threads(source: &Endpoint<'_>, workspace: &str) -> Result<Vec<ArchcarChatThread>> {
    match source.ask(ArchcarRequest::ListChatThreads {
        workspace: workspace.to_owned(),
    })? {
        ArchcarResponse::ChatThreads { threads, .. } => Ok(threads),
        ArchcarResponse::Error { message } => Err(source.refused(message)),
        other => Err(TransferError::unexpected("listing chats", &other)),
    }
}

/// The agent a chat was held with. Best effort: a chat that cannot be looked
/// up is copied without one.
pub(super) fn thread_provider(
    source: &Endpoint<'_>,
    workspace: &str,
    thread_id: i64,
) -> Option<String> {
    threads(source, workspace)
        .ok()?
        .into_iter()
        .find(|thread| thread.id == thread_id)
        .map(|thread| thread.provider)
}

/// The most recently touched chat that is not closed, if the workspace has
/// one.
pub(super) fn latest_live_thread(source: &Endpoint<'_>, workspace: &str) -> Result<Option<i64>> {
    Ok(threads(source, workspace)?
        .into_iter()
        .filter(|thread| thread.archived_at.is_none())
        .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
        .map(|thread| thread.id))
}

/// The workspace's live chats on the source, each with the session running
/// it.
///
/// The chat snapshot is the only request that maps a chat to its session id,
/// which stopping it needs: the chat id and the session id are different
/// keys. Provider events are the bulk of a snapshot and nothing here reads
/// them, so they are left behind.
pub(super) fn chats(source: &Endpoint<'_>, workspace: &str) -> Result<Vec<Chat>> {
    let mut chats = Vec::new();
    for thread in threads(source, workspace)? {
        if thread.archived_at.is_some() {
            continue;
        }
        let live_session = match source.ask(ArchcarRequest::GetChatSnapshot {
            thread_id: thread.id,
            include_provider_events: Some(false),
        })? {
            ArchcarResponse::ChatSnapshot { snapshot } => snapshot
                .live_session
                .filter(|live| !session_is_terminal(&live.status, live.runtime_state))
                .map(|live| live.session_id),
            ArchcarResponse::Error { message } => {
                return Err(source.refused(format!("reading chat {}: {message}", thread.id)))
            }
            other => {
                return Err(TransferError::unexpected(
                    format!("reading chat {}", thread.id),
                    &other,
                ))
            }
        };
        chats.push(Chat {
            thread_id: thread.id,
            provider: thread.provider,
            title: thread.title,
            updated_at: thread.updated_at,
            live_session,
        });
    }
    Ok(chats)
}

/// Step 1: get the source's agents out of the way, or refuse.
///
/// A live session is the whole reason a move is not a copy: the agent is
/// still writing the worktree the next step pushes, so the target would
/// resume from a commit the source has already moved past. Refusing by
/// default and stopping only when forced is how a daemon update treats a
/// mid-turn agent too, and nothing has been pushed or changed when the
/// refusal fires.
pub(super) fn stop_sessions(
    source: &Endpoint<'_>,
    workspace: &str,
    chats: &[Chat],
    force: bool,
    observe: Observer<'_>,
) -> Result<()> {
    let live: Vec<(&Chat, i64)> = chats
        .iter()
        .filter_map(|chat| chat.live_session.map(|session| (chat, session)))
        .collect();
    if live.is_empty() {
        return Ok(());
    }
    if !force {
        return Err(TransferError::LiveSessions {
            workspace: workspace.to_owned(),
            machine: source.label.clone(),
            sessions: live
                .iter()
                .map(|(chat, session)| LiveSession {
                    session_id: *session,
                    provider: chat.provider.clone(),
                    chat_title: chat.title.clone(),
                })
                .collect(),
        });
    }
    for (chat, session) in live {
        observe(Event::StoppingSession {
            session_id: session,
            provider: chat.provider.clone(),
            machine: source.label.clone(),
        });
        match source.ask(ArchcarRequest::KillSession {
            session_id: session,
        })? {
            ArchcarResponse::Error { message } => {
                return Err(TransferError::StopRefused {
                    session_id: session,
                    machine: source.label.clone(),
                    message,
                })
            }
            ArchcarResponse::SessionKilled {
                session_id,
                survivors,
                ..
            } if session_id == session => {
                if !survivors.is_empty() {
                    return Err(TransferError::StopSurvivors {
                        session_id: session,
                        machine: source.label.clone(),
                        pids: survivors,
                    });
                }
            }
            _ => {
                return Err(TransferError::StopUnconfirmed {
                    session_id: session,
                    machine: source.label.clone(),
                })
            }
        }
    }
    Ok(())
}

/// Step 2: get the workspace's branch onto its git remote.
///
/// Commits uncommitted source changes first, so the copy or move carries the
/// full working tree instead of asking someone to handle the checkpoint.
/// Returns the commit just pushed, so the receiving machine can check it
/// lands on exactly that, not a stale mirror or a different repository
/// sharing the path.
pub(super) fn publish_branch(
    source: &Endpoint<'_>,
    workspace: &str,
    commit_message: &str,
    observe: Observer<'_>,
) -> Result<Option<String>> {
    let visible_changes = match source.ask(ArchcarRequest::GetWorkspaceChanges {
        workspace: workspace.to_owned(),
        scope: WorkspaceChangeScope::Uncommitted,
    })? {
        ArchcarResponse::WorkspaceChanges { files, .. } => {
            if !files.is_empty() {
                observe(Event::Committing {
                    files: files.len(),
                    machine: source.label.clone(),
                });
            }
            files.len()
        }
        ArchcarResponse::Error { message } => return Err(source.refused(message)),
        other => return Err(TransferError::unexpected("reading changes", &other)),
    };
    match source.ask(ArchcarRequest::CommitWorkspaceChanges {
        workspace: workspace.to_owned(),
        message: commit_message.to_owned(),
        stage_all: true,
    })? {
        ArchcarResponse::WorkspaceCommitted { .. } => {}
        ArchcarResponse::Error { message }
            if visible_changes == 0 && message == NOTHING_TO_COMMIT => {}
        ArchcarResponse::Error { message } => {
            return Err(TransferError::CommitFailed {
                workspace: workspace.to_owned(),
                machine: source.label.clone(),
                message,
            })
        }
        other => return Err(TransferError::unexpected("committing changes", &other)),
    }
    observe(Event::Pushing {
        workspace: workspace.to_owned(),
        machine: source.label.clone(),
    });
    if let ArchcarResponse::Error { message } = source.ask(ArchcarRequest::PushBranch {
        workspace: workspace.to_owned(),
        force: false,
    })? {
        return Err(TransferError::PushFailed {
            workspace: workspace.to_owned(),
            machine: source.label.clone(),
            message,
        });
    }
    Ok(super::target::head_commit(source, workspace)?)
}

/// Step 5: retire the source workspace.
///
/// Archive, never delete: the worktree stays on disk and restoring the
/// workspace brings it back, because the one irreversible mistake a move
/// could make is throwing away work the target did not actually take.
pub(super) fn archive_workspace(
    source: &Endpoint<'_>,
    workspace: &str,
    observe: Observer<'_>,
) -> Result<()> {
    match source.ask(ArchcarRequest::ArchiveWorkspace {
        workspace: workspace.to_owned(),
        remove_worktree: false,
    })? {
        ArchcarResponse::WorkspaceUpdated { .. } => {
            observe(Event::Archived {
                workspace: workspace.to_owned(),
                machine: source.label.clone(),
            });
            Ok(())
        }
        ArchcarResponse::Error { message } => Err(TransferError::ArchiveFailed {
            workspace: workspace.to_owned(),
            machine: source.label.clone(),
            message,
        }),
        other => Err(TransferError::unexpected(
            "archiving the source workspace",
            &other,
        )),
    }
}
