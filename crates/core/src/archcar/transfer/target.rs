//! The target's half: finding what it already holds for the branch being
//! moved, and creating or adopting the workspace there.

use crate::archcar::protocol::{
    ArchcarChatThread, ArchcarChatTranscriptMessage, ArchcarRequest, ArchcarResponse,
    ArchcarWorkspaceSummary,
};
use crate::workspace::FORKED_MESSAGE_SOURCE;

use super::error::{Divergence, MISSING_REPOSITORY_PREFIX, UNKNOWN_REQUEST_MARKER};
use super::resume::is_handover;
use super::{spoken, Endpoint, Event, Observer, Result, TransferError};

/// The status a workspace summary carries once it is archived.
const ARCHIVED: &str = "archived";

/// Everything the target needs to recreate the workspace.
pub(super) struct Spec<'a> {
    pub repository_url: String,
    pub branch: String,
    pub source_branch: String,
    pub source_commit: Option<String>,
    pub base_ref: String,
    pub name: String,
    pub transcript: &'a [ArchcarChatTranscriptMessage],
    pub chat_title: Option<String>,
    pub provider: Option<String>,
    pub clone_into: Option<String>,
}

/// Step 3: the workspace on the target, created or adopted.
///
/// The import request needs nothing to address a second daemon: its handler
/// opens the *serving* daemon's own store, so which daemon receives the
/// request is which daemon gets the workspace.
///
/// Adoption is what makes a retry safe. A workspace already on the target
/// whose branch matches the branch being moved is taken to be this move's
/// own earlier attempt, and is reused instead of imported again. It matches
/// on the branch rather than the name because the branch *is* the work being
/// moved, and two worktrees on one branch is the divergence a move exists to
/// prevent. The name is a fallback, for a first attempt whose workspace the
/// target had to rename to avoid a collision.
pub(super) fn create(
    target: &Endpoint<'_>,
    spec: Spec<'_>,
    observe: Observer<'_>,
) -> Result<(String, Option<i64>)> {
    // At most one pass restores: a workspace coming back to a daemon it was
    // moved off is still there, archived, holding this branch. Restoring it
    // and re-checking is the round trip; the checks below then adopt it (or
    // refuse, if that copy has commits of its own).
    let mut restored = false;
    loop {
        match existing_workspace(target, &spec)? {
            Existing::Retired { name, branch } if !restored => {
                observe(Event::Restoring {
                    workspace: name.clone(),
                    machine: target.label.clone(),
                    branch,
                });
                if let ArchcarResponse::Error { message } =
                    target.ask(ArchcarRequest::RestoreWorkspace {
                        workspace: name.clone(),
                    })?
                {
                    return Err(TransferError::RestoreFailed {
                        workspace: name,
                        machine: target.label.clone(),
                        message,
                    });
                }
                restored = true;
            }
            Existing::Adopt(existing) => {
                observe(Event::Adopted {
                    workspace: existing.name.clone(),
                    machine: target.label.clone(),
                    branch: existing.branch.clone(),
                });
                let thread = adopted_thread(target, &existing.name, &spec, restored, observe)?;
                return Ok((existing.name, thread));
            }
            Existing::Diverged { name, branch, head } => {
                return Err(TransferError::Diverged(Box::new(Divergence {
                    workspace: name,
                    machine: target.label.clone(),
                    branch,
                    head,
                    pushed: spec.source_commit,
                    restored,
                })))
            }
            Existing::Retired { name, branch } => {
                return Err(TransferError::Retired {
                    workspace: name,
                    machine: target.label.clone(),
                    branch,
                })
            }
            Existing::NameTaken { name, used_by } => {
                return Err(TransferError::NameTaken {
                    name,
                    machine: target.label.clone(),
                    used_by,
                })
            }
            Existing::Absent => break,
        }
    }
    import_new(target, spec, observe)
}

/// The chat in an adopted workspace that holds this leg's conversation.
///
/// This leg's chat is the one seeded with *this* transcript: identified by
/// content, not by whether this pass restored, so a return trip interrupted
/// after the restore still finds (or seeds) the current conversation on
/// retry. A chat from an earlier leg cannot match: the source's transcript
/// has grown since by at least the handover it received. Any other chat is
/// stale: adopting it would drop what was said since, and its old handover
/// would read as this leg's delivery.
fn adopted_thread(
    target: &Endpoint<'_>,
    workspace: &str,
    spec: &Spec<'_>,
    restored: bool,
    observe: Observer<'_>,
) -> Result<Option<i64>> {
    match (&spec.provider, spec.transcript.is_empty()) {
        (None, _) => thread_for(target, workspace),
        (Some(_), true) if !restored => thread_for(target, workspace),
        (Some(_), true) => reseed(target, workspace, spec, true, observe).map(Some),
        (Some(_), false) => match thread_carrying(target, workspace, spec.transcript)? {
            Some(id) => Ok(Some(id)),
            None => reseed(target, workspace, spec, restored, observe).map(Some),
        },
    }
}

/// Clone the repository through `target`, so the clone is registered as one
/// of its repositories in the same step. `machine` names the target in the
/// narration; `None` means this computer.
pub(super) fn clone_repository(
    target: &Endpoint<'_>,
    repository_url: &str,
    dest: String,
    machine: Option<&str>,
    observe: Observer<'_>,
) -> Result<()> {
    observe(Event::Cloning {
        url: repository_url.to_owned(),
        dest: dest.clone(),
        machine: machine.map(str::to_owned),
    });
    match target.ask(ArchcarRequest::CloneRepository {
        url: repository_url.to_owned(),
        dest,
        name: None,
    })? {
        ArchcarResponse::Error { message } => Err(TransferError::CloneFailed {
            machine: machine.map(str::to_owned),
            message,
        }),
        response => {
            observe(Event::Reply(response));
            Ok(())
        }
    }
}

/// Type the receiving daemon's refusal of an import. The missing-clone case
/// is the one a caller can act on, by asking where to clone.
pub(super) fn import_refusal(
    machine: Option<&str>,
    repository_url: &str,
    message: &str,
) -> TransferError {
    if message.starts_with(MISSING_REPOSITORY_PREFIX) {
        TransferError::MissingRepository {
            machine: machine.map(str::to_owned),
            repository_url: repository_url.to_owned(),
            message: message.to_owned(),
        }
    } else {
        TransferError::Refused {
            machine: machine.map(str::to_owned),
            message: message.to_owned(),
        }
    }
}

fn import_new(
    target: &Endpoint<'_>,
    spec: Spec<'_>,
    observe: Observer<'_>,
) -> Result<(String, Option<i64>)> {
    if let Some(dest) = spec.clone_into {
        clone_repository(
            target,
            &spec.repository_url,
            dest,
            Some(&target.label),
            observe,
        )?;
    }

    // Resolved *after* the clone, not before: cloning registers the
    // repository, so a reading from before it ran reports "no repository
    // here" for every first-time move. Deciding the check below on that
    // stale answer rejected the branch rename the daemon does for an
    // ordinary name collision in some *other* repository, after creating the
    // workspace, with the source already stopped and its branch pushed.
    //
    // Both ways round it is now right. If the repository was absent until
    // the clone, the clone's repository has no workspaces at all, so nothing
    // there can be on our branch and a rename can only be a collision
    // elsewhere. If it was already present, the lookup scoped itself to it.
    let guarded_by_branch_rename = repository_name(target, &spec.repository_url)?.is_none();
    // The daemon renames a branch it already has, and that rename is the one
    // signal that catches a collision no lookup could see.
    let requested_branch = spec.branch.clone();
    let repository_url = spec.repository_url.clone();
    match target.ask(ArchcarRequest::ImportWorkspaceFromRemote {
        repository_url: spec.repository_url,
        branch: spec.branch,
        source_branch: Some(spec.source_branch),
        source_commit: spec.source_commit,
        base_ref: Some(spec.base_ref),
        name: Some(spec.name),
        transcript: spec.transcript.to_vec(),
        chat_title: spec.chat_title,
        provider: spec.provider,
    })? {
        ArchcarResponse::WorkspaceImported {
            workspace,
            branch,
            thread_id,
            copied_messages,
            ..
        } => {
            // The daemon suffixes a branch name it already has anywhere on
            // the machine, so a rename on its own is not evidence of
            // trouble: the collision is usually with an unrelated
            // repository, which is harmless. It only matters when the lookup
            // could not resolve this repository on the target and so never
            // got to check our own branch: then a rename is the only sign
            // that something here is already on it, and continuing would
            // leave two worktrees on one branch with two agents replaying
            // one conversation. The daemon cannot say so until the workspace
            // exists, so stop here rather than resuming into it or archiving
            // the source.
            if branch != requested_branch && guarded_by_branch_rename {
                return Err(TransferError::BranchRenamed {
                    machine: target.label.clone(),
                    requested: requested_branch,
                    workspace,
                    branch,
                });
            }
            observe(Event::Created {
                workspace: workspace.clone(),
                machine: target.label.clone(),
                branch,
                copied_messages,
            });
            Ok((workspace, thread_id))
        }
        ArchcarResponse::Error { message } => Err(import_refusal(
            Some(&target.label),
            &repository_url,
            &message,
        )),
        other => Err(TransferError::unexpected("importing the workspace", &other)),
    }
}

/// What the target already has for the branch being moved.
enum Existing {
    /// Nothing of this move's there; import.
    Absent,
    /// This move's own earlier attempt, still at the commit it pushed.
    Adopt(Box<ArchcarWorkspaceSummary>),
    /// That daemon's copy of this branch has its own commits. Importing a
    /// second workspace onto one branch is the divergence a move exists to
    /// prevent, and seeding the chat again would start that work twice.
    Diverged {
        name: String,
        branch: String,
        head: Option<String>,
    },
    /// The workspace name this move wants is already in use on that daemon.
    /// Names are unique machine-wide, and the daemon quietly versions both
    /// the name *and* the branch around a collision, leaving a workspace a
    /// retry can no longer recognise by either.
    NameTaken { name: String, used_by: String },
    /// Holding our branch, but archived. It cannot be adopted (resuming
    /// inside a workspace the target has retired is invisible on its board)
    /// and it must not be imported around either: the daemon suffixes a
    /// branch it already has, so that would quietly produce a second
    /// worktree with a second agent replaying the same conversation.
    Retired { name: String, branch: String },
}

/// What the target already holds for this branch, and whether it is safe to
/// reuse.
///
/// A branch or workspace name is not an identity (two repositories routinely
/// share both), so candidates are first narrowed to the same repository,
/// resolved on the target by remote URL rather than by the source's name for
/// it: registration names are per daemon.
///
/// Then the commit decides, three ways rather than two. Within one
/// repository a branch name *is* the branch, so a workspace sitting on it is
/// either this move's own attempt (same commit, safe to adopt and resume) or
/// work that has moved on (refuse).
fn existing_workspace(target: &Endpoint<'_>, spec: &Spec<'_>) -> Result<Existing> {
    let (branch, name) = (spec.branch.as_str(), spec.name.as_str());
    let workspaces = match target.ask(ArchcarRequest::ListWorkspaces)? {
        ArchcarResponse::Workspaces { workspaces } => workspaces,
        ArchcarResponse::Error { message } => return Err(target.refused(message)),
        other => {
            return Err(TransferError::unexpected(
                "listing the target's workspaces",
                &other,
            ))
        }
    };
    let repository = repository_name(target, &spec.repository_url)?;
    // Everything in this repository, archived included. Archived rows are
    // not adoptable, but they still *hold their branch*, so they have to be
    // seen here or the import collides with one and suffixes its way into a
    // duplicate.
    let in_repository: Vec<&ArchcarWorkspaceSummary> = workspaces
        .iter()
        .filter(|candidate| match &repository {
            Some(repository) => &candidate.repository_name == repository,
            // The target has no repository at this URL as far as this lookup
            // can tell; the daemon's own matcher is more forgiving, so the
            // check after the import covers what is missed here.
            None => false,
        })
        .collect();

    let on_branch = in_repository
        .iter()
        .find(|candidate| candidate.branch == branch)
        .copied();
    if let Some(matched) = on_branch {
        if matched.status == ARCHIVED {
            return Ok(Existing::Retired {
                name: matched.name.clone(),
                branch: matched.branch.clone(),
            });
        }
    }

    // Without a pushed sha there is nothing to compare, so a branch match is
    // taken at face value. Seeding again is still blocked downstream: the
    // handover only happens for a chat that has not already had one.
    let Some(expected) = spec.source_commit.as_deref() else {
        return Ok(match on_branch {
            Some(matched) => Existing::Adopt(Box::new(matched.clone())),
            None => Existing::Absent,
        });
    };

    // Our own earlier attempt, found by *what it is* rather than what it is
    // called: in this repository, at the commit this move pushed. Checked
    // before the branch, because a first attempt the daemon versioned around
    // a name collision sits on neither the branch nor the name we would look
    // for, and this is the only thing that still recognises it.
    for candidate in &in_repository {
        if candidate.status == ARCHIVED {
            continue;
        }
        if head_commit(target, &candidate.name)?
            .as_deref()
            .is_some_and(|head| commits_match(head, expected))
        {
            return Ok(Existing::Adopt(Box::new((*candidate).clone())));
        }
    }

    if let Some(matched) = on_branch {
        let head = head_commit(target, &matched.name)?;
        return Ok(
            if head
                .as_deref()
                .is_some_and(|head| commits_match(head, expected))
            {
                Existing::Adopt(Box::new(matched.clone()))
            } else {
                Existing::Diverged {
                    name: matched.name.clone(),
                    branch: matched.branch.clone(),
                    head,
                }
            },
        );
    }

    // Nothing of ours is there. Before importing, refuse a name already in
    // use anywhere on that daemon.
    if let Some(taken) = workspaces
        .iter()
        .find(|candidate| candidate.name == name)
        .or_else(|| {
            // A branch is unique per repository, so only this repository's
            // own copy of it can force a rename.
            in_repository
                .iter()
                .find(|candidate| candidate.branch == branch)
                .copied()
        })
    {
        return Ok(Existing::NameTaken {
            name: name.to_owned(),
            used_by: format!(
                "`{}` ({}, branch {})",
                taken.name, taken.repository_name, taken.branch
            ),
        });
    }
    Ok(Existing::Absent)
}

/// What the target calls the repository at `repository_url`.
///
/// Registration names are per daemon (one clone can be `app` here and
/// `my-app` there), so the source's name cannot filter the target's
/// workspaces. Matched on the remote URL instead: exactly, then by its
/// `owner/repo` tail, which is how the same repository appears across the
/// `git@host:`, `https://host/` and `ssh://host:22/` forms two machines use.
fn repository_name(target: &Endpoint<'_>, repository_url: &str) -> Result<Option<String>> {
    let repositories = match target.ask(ArchcarRequest::ListRepositories)? {
        ArchcarResponse::Repositories { repositories, .. } => repositories,
        ArchcarResponse::Error { message } => return Err(target.refused(message)),
        other => {
            return Err(TransferError::unexpected(
                "listing the target's repositories",
                &other,
            ))
        }
    };
    let wanted = repository_url_tail(repository_url);
    Ok(repositories
        .iter()
        .find(|repo| repo.remote_url.as_deref() == Some(repository_url))
        .or_else(|| {
            repositories.iter().find(|repo| {
                !wanted.is_empty()
                    && repo
                        .remote_url
                        .as_deref()
                        .map(repository_url_tail)
                        .as_deref()
                        == Some(wanted.as_str())
            })
        })
        .map(|repo| repo.name.clone()))
}

/// The `owner/repo` tail of a git remote URL, lowercased and without `.git`.
#[must_use]
pub fn repository_url_tail(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let path = trimmed
        .split_once("://")
        .map_or(trimmed, |(_, rest)| rest);
    // `git@host:owner/repo` and `host:22/owner/repo` both reduce to the tail.
    let path = path.split_once(':').map_or(path, |(_, rest)| rest);
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    segments[segments.len().saturating_sub(2)..]
        .join("/")
        .to_ascii_lowercase()
}

/// Two abbreviated shas naming one commit. Both ends report abbreviated
/// shas, so neither width is fixed.
#[must_use]
pub fn commits_match(left: &str, right: &str) -> bool {
    let left = left.trim().to_ascii_lowercase();
    let right = right.trim().to_ascii_lowercase();
    let shared = left.len().min(right.len());
    shared >= 7
        && left.bytes().all(|byte| byte.is_ascii_hexdigit())
        && right.bytes().all(|byte| byte.is_ascii_hexdigit())
        && left[..shared] == right[..shared]
}

/// The commit a workspace is at, as its daemon abbreviates it.
pub(super) fn head_commit(endpoint: &Endpoint<'_>, workspace: &str) -> Result<Option<String>> {
    Ok(
        match endpoint.ask(ArchcarRequest::GetRecentCommits {
            workspace: workspace.to_owned(),
            limit: Some(1),
        })? {
            ArchcarResponse::RecentCommits { log, .. } => {
                log.split_whitespace().next().map(str::to_owned)
            }
            _ => None,
        },
    )
}

/// Open a chat on the target for a conversation the import did not seed.
///
/// Only reached for a source chat with an empty transcript: there is nothing
/// to carry, so the thread is created under the same provider and title and
/// the continuation prompt goes into it.
pub(super) fn create_thread(
    target: &Endpoint<'_>,
    workspace: &str,
    provider: &str,
    title: &str,
) -> Result<i64> {
    match target.ask(ArchcarRequest::CreateChatThread {
        workspace: workspace.to_owned(),
        provider: provider.to_owned(),
        title: title.to_owned(),
    })? {
        ArchcarResponse::ChatThreadCreated { thread } => Ok(thread.id),
        ArchcarResponse::Error { message } => Err(TransferError::ChatNotOpened {
            workspace: workspace.to_owned(),
            machine: target.label.clone(),
            message,
        }),
        other => Err(TransferError::unexpected(
            "opening a chat on the target",
            &other,
        )),
    }
}

/// What listing a workspace's chats on the target came back with.
enum Listed {
    /// The chats that are not closed.
    Live(Vec<ArchcarChatThread>),
    Refused(String),
    Other(Box<ArchcarResponse>),
}

fn live_threads(target: &Endpoint<'_>, workspace: &str) -> Result<Listed> {
    Ok(
        match target.ask(ArchcarRequest::ListChatThreads {
            workspace: workspace.to_owned(),
        })? {
            ArchcarResponse::ChatThreads { threads, .. } => Listed::Live(
                threads
                    .into_iter()
                    .filter(|thread| thread.archived_at.is_none())
                    .collect(),
            ),
            ArchcarResponse::Error { message } => Listed::Refused(message),
            other => Listed::Other(Box::new(other)),
        },
    )
}

/// The live chat in `workspace` whose seeded rows are exactly `transcript`.
fn thread_carrying(
    target: &Endpoint<'_>,
    workspace: &str,
    transcript: &[ArchcarChatTranscriptMessage],
) -> Result<Option<i64>> {
    let threads = match live_threads(target, workspace)? {
        Listed::Live(threads) => threads,
        Listed::Refused(message) => return Err(target.refused(message)),
        Listed::Other(_) => return Ok(None),
    };
    for thread in threads {
        if let ArchcarResponse::ChatSnapshot { snapshot } =
            target.ask(ArchcarRequest::GetChatSnapshot {
                thread_id: thread.id,
                include_provider_events: Some(false),
            })?
        {
            let seeded = snapshot
                .messages
                .iter()
                .filter(|message| message.source == FORKED_MESSAGE_SOURCE)
                .map(|message| (message.role.as_str(), message.content.as_str()));
            if seeded.eq(spoken(transcript)) {
                return Ok(Some(thread.id));
            }
        }
    }
    Ok(None)
}

/// Seed the moving conversation into a fresh chat, first closing the
/// workspace's other chats when it was just restored (they are the
/// conversation as it left). Closing is reversible.
fn reseed(
    target: &Endpoint<'_>,
    workspace: &str,
    spec: &Spec<'_>,
    close_stale: bool,
    observe: Observer<'_>,
) -> Result<i64> {
    if close_stale {
        if let Listed::Live(threads) = live_threads(target, workspace)? {
            for thread in threads {
                if let ArchcarResponse::Error { message } =
                    target.ask(ArchcarRequest::CloseChatThread {
                        thread_id: thread.id,
                    })?
                {
                    return Err(TransferError::StaleChatNotClosed {
                        workspace: workspace.to_owned(),
                        machine: target.label.clone(),
                        message,
                    });
                }
            }
        }
    }
    seed_chat(target, workspace, spec, observe)
}

fn seed_chat(
    target: &Endpoint<'_>,
    workspace: &str,
    spec: &Spec<'_>,
    observe: Observer<'_>,
) -> Result<i64> {
    match target.ask(ArchcarRequest::SeedChatThread {
        workspace: workspace.to_owned(),
        transcript: spec.transcript.to_vec(),
        chat_title: spec.chat_title.clone(),
        provider: spec.provider.clone(),
    })? {
        ArchcarResponse::ChatThreadCreated { thread } => {
            observe(Event::ConversationSeeded {
                workspace: workspace.to_owned(),
                machine: target.label.clone(),
            });
            Ok(thread.id)
        }
        ArchcarResponse::Error { message } if message.contains(UNKNOWN_REQUEST_MARKER) => {
            Err(TransferError::TargetTooOld {
                machine: target.label.clone(),
            })
        }
        ArchcarResponse::Error { message } => Err(target.refused(message)),
        other => Err(TransferError::unexpected(
            format!("seeding the chat on {}", target.label),
            &other,
        )),
    }
}

/// The chat in an adopted workspace that actually holds the moved
/// conversation.
///
/// "Newest thread" is not good enough. Adoption proves the *workspace* is
/// this move's (same repository, same branch, same commit) but says nothing
/// about which chat in it is the imported one, and someone who opened their
/// own chat there after an interrupted move would have the handover
/// delivered into that instead. So the imported chat is identified rather
/// than guessed, in order of how strong the evidence is:
///
/// 1. A chat this move has already handed over (a delivered, non-seeded
///    handover message). A retry then leaves exactly that one alone.
/// 2. A chat carrying seeded history, which is what an import writes.
/// 3. Failing both, the most recently touched one. A workspace adopted
///    before its chat was ever seeded has nothing better to offer, and the
///    caller refuses rather than guessing when a conversation was supposed
///    to be here.
fn thread_for(target: &Endpoint<'_>, workspace: &str) -> Result<Option<i64>> {
    let mut live = match live_threads(target, workspace)? {
        Listed::Live(threads) => threads,
        Listed::Refused(message) => return Err(target.refused(message)),
        Listed::Other(other) => {
            return Err(TransferError::unexpected(
                "listing the target's chats",
                &other,
            ))
        }
    };
    live.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    let mut seeded = None;
    for thread in &live {
        // A chat that cannot be read is not evidence either way.
        if let ArchcarResponse::ChatSnapshot { snapshot } =
            target.ask(ArchcarRequest::GetChatSnapshot {
                thread_id: thread.id,
                include_provider_events: Some(false),
            })?
        {
            if snapshot.messages.iter().any(is_handover) {
                return Ok(Some(thread.id));
            }
            if seeded.is_none()
                && snapshot
                    .messages
                    .iter()
                    .any(|message| message.source == FORKED_MESSAGE_SOURCE)
            {
                seeded = Some(thread.id);
            }
        }
    }
    Ok(seeded.or_else(|| live.first().map(|thread| thread.id)))
}
