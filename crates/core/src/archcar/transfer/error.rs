//! Why a copy or a move between two daemons stopped, as a type.
//!
//! `Display` is the sentence the CLI prints. Other surfaces branch on the
//! variant and phrase it themselves, so nothing has to read the text.

use std::fmt;

use crate::archcar::protocol::{archcar_response_summary, ArchcarResponse};

/// What `import_workspace_from_remote` says when the receiving daemon has no
/// clone of the repository. The daemon's reply carries no error code yet, so
/// this prefix is the contract; the server builds its message from it.
pub const MISSING_REPOSITORY_PREFIX: &str = "no repository here has remote";

/// What a commit of nothing is refused with. A clean source is not a failure.
pub(super) const NOTHING_TO_COMMIT: &str = "stage at least one file before committing";

/// How a daemon too old for a request answers it.
pub(super) const UNKNOWN_REQUEST_MARKER: &str = "unknown variant";

/// A session on the source that is still running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSession {
    pub session_id: i64,
    pub provider: String,
    pub chat_title: String,
}

/// A workspace on the target that sits on the moved branch at another
/// commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    pub workspace: String,
    pub machine: String,
    pub branch: String,
    /// The commit the target's copy is at, when it would say.
    pub head: Option<String>,
    /// The commit this move pushed.
    pub pushed: Option<String>,
    /// This run brought that workspace back from the archive first.
    pub restored: bool,
}

#[derive(Debug)]
pub enum TransferError {
    /// The request never got an answer. Holds the transport's own error.
    Wire(anyhow::Error),
    /// A daemon turned a request down, in its own words. `machine` is absent
    /// only where the CLI has always printed the message bare.
    Refused {
        machine: Option<String>,
        message: String,
    },
    /// A reply of a type the request is never answered with.
    Unexpected {
        doing: String,
        summary: String,
    },
    /// Both ends report the same identity.
    SameDaemon {
        from: String,
        to: String,
    },
    /// One end would not say who it is, and both have the same address.
    SameAddress {
        machine: String,
    },
    WorkspaceNotFound {
        workspace: String,
        machine: String,
    },
    /// The repository has no remote, so no other machine can match a clone.
    /// `moving` tells a move from a copy.
    NoRemoteUrl {
        repository: String,
        machine: String,
        moving: bool,
    },
    ChatNotFound {
        thread_id: i64,
        workspace: String,
        machine: String,
    },
    /// The source still has agents running and stopping them was not asked
    /// for. Nothing has changed.
    LiveSessions {
        workspace: String,
        machine: String,
        sessions: Vec<LiveSession>,
    },
    StopRefused {
        session_id: i64,
        machine: String,
        message: String,
    },
    /// The session was stopped but left processes behind.
    StopSurvivors {
        session_id: i64,
        machine: String,
        pids: Vec<u32>,
    },
    StopUnconfirmed {
        session_id: i64,
        machine: String,
    },
    CommitFailed {
        workspace: String,
        machine: String,
        message: String,
    },
    PushFailed {
        workspace: String,
        machine: String,
        message: String,
    },
    /// The receiving daemon has no clone of the repository.
    MissingRepository {
        machine: Option<String>,
        repository_url: String,
        message: String,
    },
    CloneFailed {
        machine: Option<String>,
        message: String,
    },
    RestoreFailed {
        workspace: String,
        machine: String,
        message: String,
    },
    /// The target's copy of the branch has commits of its own.
    Diverged(Box<Divergence>),
    /// An archived workspace on the target holds the branch and could not be
    /// brought back.
    Retired {
        workspace: String,
        machine: String,
        branch: String,
    },
    NameTaken {
        name: String,
        machine: String,
        used_by: String,
    },
    /// The target already had the branch and made the workspace on another.
    BranchRenamed {
        machine: String,
        requested: String,
        workspace: String,
        branch: String,
    },
    /// The workspace is on the target but the conversation never arrived.
    ConversationMissing {
        target_workspace: String,
        target: String,
        workspace: String,
        source: String,
    },
    ChatNotOpened {
        workspace: String,
        machine: String,
        message: String,
    },
    StaleChatNotClosed {
        workspace: String,
        machine: String,
        message: String,
    },
    TargetTooOld {
        machine: String,
    },
    /// The moved chat is a shell: there are no turns to resume.
    NothingToResume {
        workspace: String,
        provider: String,
        machine: String,
    },
    SessionNotStarted {
        workspace: String,
        machine: String,
        message: String,
    },
    HandoverRefused {
        workspace: String,
        machine: String,
        message: String,
    },
    /// The session on the target ended before it took the conversation.
    /// `vanished` when it was seen running and then was no longer listed.
    SessionEnded {
        workspace: String,
        machine: String,
        vanished: bool,
    },
    HandoverTimedOut {
        workspace: String,
        machine: String,
        seconds: u64,
    },
    ArchiveFailed {
        workspace: String,
        machine: String,
        message: String,
    },
}

impl TransferError {
    pub(super) fn refused(machine: &str, message: impl Into<String>) -> Self {
        Self::Refused {
            machine: Some(machine.to_owned()),
            message: message.into(),
        }
    }

    pub(super) fn unexpected(doing: impl Into<String>, response: &ArchcarResponse) -> Self {
        Self::Unexpected {
            doing: doing.into(),
            summary: archcar_response_summary(response),
        }
    }

    /// Whether anything on either machine may have changed when this was
    /// raised. `false` means the refusal came before the first write.
    #[must_use]
    pub fn left_everything_alone(&self) -> bool {
        matches!(
            self,
            Self::SameDaemon { .. }
                | Self::SameAddress { .. }
                | Self::WorkspaceNotFound { .. }
                | Self::NoRemoteUrl { .. }
                | Self::ChatNotFound { .. }
                | Self::LiveSessions { .. }
        )
    }
}

impl From<anyhow::Error> for TransferError {
    fn from(error: anyhow::Error) -> Self {
        Self::Wire(error)
    }
}

impl std::error::Error for TransferError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Wire(error) => error.source(),
            _ => None,
        }
    }
}

fn unknown_commit(head: Option<&String>) -> &str {
    head.map_or("an unknown commit", String::as_str)
}

fn pushed_commit(pushed: Option<&String>) -> &str {
    pushed.map_or("commit", String::as_str)
}

impl fmt::Display for TransferError {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wire(error) => write!(f, "{error}"),
            Self::Refused {
                machine: Some(machine),
                message,
            } => write!(f, "{machine}: {message}"),
            Self::Refused {
                machine: None,
                message,
            } => write!(f, "{message}"),
            Self::Unexpected { doing, summary } => {
                write!(f, "unexpected response {doing}: {summary}")
            }
            Self::SameDaemon { from, to } => write!(
                f,
                "`--from {from}` and `--to {to}` are the same daemon reached two ways; a transfer \
                 needs two. Moving a workspace onto the daemon it is already on would archive the \
                 very workspace it just resumed"
            ),
            Self::SameAddress { machine } => write!(
                f,
                "`--from` and `--to` are the same daemon ({machine}); a transfer needs two"
            ),
            Self::WorkspaceNotFound { workspace, machine } => {
                write!(f, "`{workspace}` is not a workspace on {machine}")
            }
            Self::NoRemoteUrl {
                repository,
                machine,
                moving: true,
            } => write!(
                f,
                "repository `{repository}` on {machine} has no remote URL, so there is nothing \
                 for the target to match a clone against"
            ),
            Self::NoRemoteUrl {
                repository,
                machine,
                moving: false,
            } => write!(
                f,
                "repository `{repository}` on {machine} has no remote URL, so there is nothing to \
                 match a local clone against"
            ),
            Self::ChatNotFound {
                thread_id,
                workspace,
                machine,
            } => write!(
                f,
                "chat {thread_id} is not a live chat of `{workspace}` on {machine}"
            ),
            Self::LiveSessions {
                workspace,
                machine,
                sessions,
            } => {
                let named = sessions
                    .iter()
                    .map(|session| {
                        format!(
                            "session {} ({}, \"{}\")",
                            session.session_id, session.provider, session.chat_title
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let count = if sessions.len() == 1 {
                    "a session".to_owned()
                } else {
                    format!("{} sessions", sessions.len())
                };
                write!(
                    f,
                    "`{workspace}` on {machine} still has {count} running: {named}. Nothing has \
                     been pushed and nothing has changed. Let it finish, or retry with `--force` \
                     to stop it — its turn is lost either way"
                )
            }
            Self::StopRefused {
                session_id,
                machine,
                message,
            } => write!(
                f,
                "could not stop session {session_id} on {machine}: {message}"
            ),
            Self::StopSurvivors {
                session_id,
                machine,
                pids,
            } => {
                let pids = pids
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    f,
                    "session {session_id} on {machine} still has running processes: {pids}; \
                     nothing has been pushed"
                )
            }
            Self::StopUnconfirmed {
                session_id,
                machine,
            } => write!(
                f,
                "{machine} did not confirm session {session_id} stopped; update the source daemon \
                 and retry; nothing has been pushed"
            ),
            Self::CommitFailed {
                workspace,
                machine,
                message,
            } => write!(f, "could not commit `{workspace}` on {machine}: {message}"),
            Self::PushFailed {
                workspace,
                machine,
                message,
            } => write!(f, "could not push `{workspace}` on {machine}: {message}"),
            Self::MissingRepository {
                machine: Some(machine),
                message,
                ..
            } => write!(f, "{machine}: {message}"),
            Self::MissingRepository {
                machine: None,
                message,
                ..
            } => write!(f, "{message}"),
            Self::CloneFailed {
                machine: Some(machine),
                message,
            } => write!(f, "clone on {machine} failed: {message}"),
            Self::CloneFailed {
                machine: None,
                message,
            } => write!(f, "clone failed: {message}"),
            Self::RestoreFailed {
                workspace,
                machine,
                message,
            } => write!(
                f,
                "restoring `{workspace}` on {machine} failed: {message}. Nothing else has been \
                 changed there; restore or delete it on that machine and re-run the transfer"
            ),
            Self::Diverged(diverged) => {
                let Divergence {
                    workspace,
                    machine,
                    branch,
                    head,
                    pushed,
                    restored,
                } = diverged.as_ref();
                let (head, pushed) = (
                    unknown_commit(head.as_ref()),
                    pushed_commit(pushed.as_ref()),
                );
                if *restored {
                    write!(
                        f,
                        "restored `{workspace}` on {machine} to take this workspace back, but it \
                         is at {head} on branch {branch}, not the {pushed} this transfer pushed — \
                         the work moved on after it left, and there is no fast-forward step yet. \
                         `{workspace}` is active there again; pull {branch} into it on that \
                         machine and re-run the transfer"
                    )
                } else {
                    write!(
                        f,
                        "`{workspace}` on {machine} is on branch {branch} but at {head}, not the \
                         {pushed} this transfer pushed — that daemon's copy of this branch has \
                         its own commits. Importing a second workspace onto one branch is what \
                         this command exists to prevent, and re-seeding its chat would start that \
                         work twice, so nothing has been changed. If the transfer already \
                         completed there is nothing to re-run; otherwise move or rename \
                         `{workspace}` on {machine} and retry"
                    )
                }
            }
            Self::Retired {
                workspace,
                machine,
                branch,
            } => write!(
                f,
                "`{workspace}` on {machine} is archived but still holds branch {branch}, the \
                 branch this transfer moves. It cannot be resumed while archived, and importing \
                 alongside it would put a second worktree on a `-v2` branch with another agent \
                 replaying this conversation — so nothing has been changed. Restore it there \
                 (`archductor workspace restore {workspace}`) to continue the transfer into it, \
                 or delete it if it is finished with"
            ),
            Self::NameTaken {
                name,
                machine,
                used_by,
            } => write!(
                f,
                "{machine} already uses the workspace name `{name}` for {used_by}, and it keeps \
                 those names unique — so importing would quietly rename this transfer's workspace \
                 *and* its branch to `-v2` forms, leaving something a retry could no longer \
                 recognise. Nothing has been changed. Give it a free name with `--name <name>` \
                 (and `--branch <branch>` if that collides too), or clear the one on {machine} \
                 first"
            ),
            Self::BranchRenamed {
                machine,
                requested,
                workspace,
                branch,
            } => write!(
                f,
                "{machine} already has branch {requested}, so it created `{workspace}` on \
                 {branch} instead. That would be a second worktree on this branch with another \
                 agent replaying the same conversation, so the transfer stopped here: nothing was \
                 resumed and the source workspace was not archived. Remove `{workspace}` on \
                 {machine}, sort out what already holds {requested} there, and re-run"
            ),
            Self::ConversationMissing {
                target_workspace,
                target,
                workspace,
                source,
            } => write!(
                f,
                "`{target_workspace}` is on {target} but has none of the conversation, so an \
                 earlier attempt created it without the chat. Remove that workspace there and \
                 re-run; `{workspace}` on {source} has been left alone"
            ),
            Self::ChatNotOpened {
                workspace,
                machine,
                message,
            } => write!(
                f,
                "could not open a chat for `{workspace}` on {machine}: {message}"
            ),
            Self::StaleChatNotClosed {
                workspace,
                machine,
                message,
            } => write!(
                f,
                "closing a stale chat in `{workspace}` on {machine} failed: {message}"
            ),
            Self::TargetTooOld { machine } => write!(
                f,
                "{machine} is too old to take a conversation into a workspace it already has; \
                 update it (`archductor remote update`) and re-run the transfer"
            ),
            Self::NothingToResume {
                workspace,
                provider,
                machine,
            } => write!(
                f,
                "the chat moved with `{workspace}` runs under `{provider}`, which has no turns to \
                 resume; the workspace is on {machine} and its branch is pushed, but start a \
                 session there yourself"
            ),
            Self::SessionNotStarted {
                workspace,
                machine,
                message,
            } => write!(
                f,
                "could not start a session for `{workspace}` on {machine}: {message}"
            ),
            Self::HandoverRefused {
                workspace,
                machine,
                message,
            } => write!(
                f,
                "started a session for `{workspace}` on {machine} but could not hand it the \
                 conversation: {message}"
            ),
            Self::SessionEnded {
                workspace,
                machine,
                vanished,
            } => write!(
                f,
                "the session started for `{workspace}` on {machine} {} before taking the \
                 conversation, so it was never delivered; `{workspace}` on the source has been \
                 left alone — fix the agent there and re-run",
                if *vanished { "disappeared" } else { "stopped" }
            ),
            Self::HandoverTimedOut {
                workspace,
                machine,
                seconds,
            } => write!(
                f,
                "the conversation was queued for `{workspace}` on {machine} but no session there \
                 had taken it within {seconds}s; the source workspace has been left alone"
            ),
            Self::ArchiveFailed {
                workspace,
                machine,
                message,
            } => write!(
                f,
                "`{workspace}` is live on {machine} but could not be archived on {machine}: \
                 {message}"
            ),
        }
    }
}
