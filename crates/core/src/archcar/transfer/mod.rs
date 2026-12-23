//! Copying and moving a workspace between two daemons.
//!
//! One implementation for every surface: the CLI's `remote import` and
//! `remote transfer`, and the desktop app's "Copy to this machine" and
//! "Transfer to…". The caller supplies a [`Wire`] to each daemon; neither
//! daemon talks to the other.
//!
//! - [`import`] copies. The source keeps running and the carried chat lands
//!   inert, for a person to pick up.
//! - [`transfer`] moves. In order: stop the source's sessions, push its
//!   branch, recreate the workspace on the target, start a session there and
//!   hand it the conversation, and only then archive the source. It is safe
//!   to run again after a failure: finished steps are detected and skipped.
//!
//! What happened is reported three ways. The return value is the outcome;
//! [`TransferError`] says why it stopped, typed, with the CLI's sentence as
//! its `Display`; and [`Event`]s are narrated to the caller as they happen,
//! so a terminal can print them and a window can show a step as running.

mod error;
mod resume;
pub mod scripted;
mod source;
mod target;

#[cfg(test)]
mod tests;

use std::time::Duration;

use crate::archcar::client::ArchcarClient;
use crate::archcar::protocol::{ArchcarChatTranscriptMessage, ArchcarRequest, ArchcarResponse};
use crate::session_state::AgentSessionState;

pub use error::{Divergence, LiveSession, TransferError, MISSING_REPOSITORY_PREFIX};
pub use resume::{resume_message, PREAMBLE_PREFIX};
pub use target::{commits_match, repository_url_tail};

type Result<T> = std::result::Result<T, TransferError>;

/// One blocking round trip to a daemon. A refusal is still `Ok`, as the wire
/// sends it: a reply of type `error`.
pub trait Wire {
    /// # Errors
    /// When no reply arrived or it could not be decoded.
    fn send(&self, request: ArchcarRequest) -> anyhow::Result<ArchcarResponse>;
}

impl Wire for ArchcarClient {
    fn send(&self, request: ArchcarRequest) -> anyhow::Result<ArchcarResponse> {
        ArchcarClient::send(self, request)
    }
}

impl<F> Wire for F
where
    F: Fn(ArchcarRequest) -> anyhow::Result<ArchcarResponse>,
{
    fn send(&self, request: ArchcarRequest) -> anyhow::Result<ArchcarResponse> {
        self(request)
    }
}

/// One end of a copy or a move.
pub struct Endpoint<'a> {
    /// What to call the daemon in messages.
    pub label: String,
    /// How it was reached. Only compared, as the weaker same-daemon check.
    pub address: String,
    pub wire: &'a dyn Wire,
}

impl Endpoint<'_> {
    fn ask(&self, request: ArchcarRequest) -> Result<ArchcarResponse> {
        self.wire.send(request).map_err(TransferError::Wire)
    }

    fn refused(&self, message: impl Into<String>) -> TransferError {
        TransferError::refused(&self.label, message)
    }
}

/// The five steps of a move, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// Stop the source's sessions.
    Stop,
    /// Commit and push the source's branch.
    Publish,
    /// Create or adopt the workspace on the target.
    Create,
    /// Start a session on the target and hand it the conversation.
    Resume,
    /// Archive the source workspace.
    Retire,
}

impl Step {
    pub const ALL: [Self; 5] = [
        Self::Stop,
        Self::Publish,
        Self::Create,
        Self::Resume,
        Self::Retire,
    ];
}

/// Something that happened along the way, in the order it happened.
#[derive(Debug, Clone)]
pub enum Event {
    /// A step of a move is starting.
    Step(Step),
    /// One end would not say who it is, so the two were only compared as
    /// addresses.
    IdentityUnverified {
        from: String,
        to: String,
    },
    StoppingSession {
        session_id: i64,
        provider: String,
        machine: String,
    },
    Committing {
        files: usize,
        machine: String,
    },
    Pushing {
        workspace: String,
        machine: String,
    },
    /// An archived workspace on the target holds the branch: this workspace
    /// is coming back, and that one is being restored.
    Restoring {
        workspace: String,
        machine: String,
        branch: String,
    },
    /// The target already has this workspace from an earlier attempt.
    Adopted {
        workspace: String,
        machine: String,
        branch: String,
    },
    /// `machine` is absent when the clone is on this computer.
    Cloning {
        url: String,
        dest: String,
        machine: Option<String>,
    },
    /// A daemon's reply worth showing as it came: the clone, the import.
    Reply(Box<ArchcarResponse>),
    Created {
        workspace: String,
        machine: String,
        branch: String,
        copied_messages: usize,
    },
    ConversationSeeded {
        workspace: String,
        machine: String,
    },
    NoChatMoved {
        workspace: String,
        machine: String,
    },
    AlreadyHandedOver {
        workspace: String,
        machine: String,
    },
    StartingSession {
        provider: String,
        workspace: String,
        machine: String,
    },
    HandedOver {
        machine: String,
    },
    Archived {
        workspace: String,
        machine: String,
    },
    Moved {
        workspace: String,
        from: String,
        to: String,
        target_workspace: String,
    },
}

/// Where narration goes.
pub type Observer<'a> = &'a mut dyn FnMut(Event);

/// How far a move got. A failure after the source was stopped leaves real
/// state on two machines, so a caller can say what exists rather than only
/// what broke; the same move run again picks up from here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub sessions_stopped: bool,
    pub pushed_commit: Option<String>,
    pub target_workspace: Option<String>,
    pub target_thread: Option<i64>,
    pub message_delivered: bool,
    pub source_archived: bool,
}

impl Progress {
    /// Whether `step` has finished.
    #[must_use]
    pub fn finished(&self, step: Step) -> bool {
        match step {
            Step::Stop => self.sessions_stopped,
            Step::Publish => self.pushed_commit.is_some(),
            Step::Create => self.target_workspace.is_some(),
            Step::Resume => self.message_delivered,
            Step::Retire => self.source_archived,
        }
    }
}

/// How long a move waits for the target's session to take the conversation,
/// and how often it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    pub poll: Duration,
    pub patience: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(100),
            patience: Duration::from_secs(60),
        }
    }
}

/// A move, as asked for.
pub struct Transfer<'a> {
    /// The workspace's name on the source.
    pub workspace: &'a str,
    pub source: &'a Endpoint<'a>,
    pub target: &'a Endpoint<'a>,
    /// The chat to move. `None` moves the most recently touched live chat.
    pub thread_id: Option<i64>,
    /// Name and branch on the target. `None` keeps the source's.
    pub name: Option<String>,
    pub branch: Option<String>,
    /// Clone the repository here on the target first, when it has none.
    pub clone_into: Option<String>,
    /// Stop the source's sessions even if an agent is mid-turn.
    pub force: bool,
    pub pace: Pace,
}

/// What a finished move left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The workspace's name on the source, where it is now archived.
    pub workspace: String,
    pub target_workspace: String,
    pub target_thread: Option<i64>,
}

/// Which chat a copy carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatChoice {
    /// No conversation.
    None,
    /// The most recently touched live chat, when there is one.
    Latest,
    Thread(i64),
}

/// A copy, as asked for.
pub struct Import<'a> {
    /// The workspace's name on the source.
    pub workspace: &'a str,
    pub source: &'a Endpoint<'a>,
    /// The daemon that receives the copy.
    pub target: &'a Endpoint<'a>,
    pub chat: ChatChoice,
    pub name: Option<String>,
    pub branch: Option<String>,
    pub clone_into: Option<String>,
}

/// What a finished copy made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub workspace: String,
    pub branch: String,
    pub thread_id: Option<i64>,
    pub copied_messages: usize,
}

/// Whether a session that reports `status` and `runtime_state` has ended. A
/// provider that fails its handshake leaves `status` at "running" while its
/// runtime state is terminal, so both are read.
#[must_use]
pub fn session_is_terminal(status: &str, runtime_state: AgentSessionState) -> bool {
    !matches!(status, "running")
        || matches!(
            runtime_state,
            AgentSessionState::Interrupted
                | AgentSessionState::Failed
                | AgentSessionState::Exited
                | AgentSessionState::Archived
        )
}

/// Copy a workspace from `source` onto `target`.
///
/// The branch is the work. It crosses machines through the git remote, so
/// the source is committed and pushed before there is anything to start from.
///
/// # Errors
/// [`TransferError::MissingRepository`] when the target has no clone of the
/// repository and no `clone_into` was given; picking a folder on someone's
/// disk is not this function's call. Any other [`TransferError`] otherwise.
pub fn import(spec: Import<'_>, observe: Observer<'_>) -> Result<Imported> {
    let Import {
        workspace,
        source,
        target,
        chat,
        name,
        branch,
        clone_into,
    } = spec;
    let remote_workspace = source::find_workspace(source, workspace)?;
    let repository_url = source::repository_url(source, &remote_workspace.repository_name, false)?;

    let thread_id = match chat {
        ChatChoice::None => None,
        ChatChoice::Thread(id) => Some(id),
        ChatChoice::Latest => source::latest_live_thread(source, &remote_workspace.name)?,
    };
    let (transcript, chat_title) = match thread_id {
        Some(thread_id) => {
            let (messages, title) = source::transcript(source, thread_id)?;
            (messages, Some(title))
        }
        None => (Vec::new(), None),
    };
    // The chat continues under the agent it was held with; the daemon would
    // otherwise default an imported chat to Codex.
    let provider =
        thread_id.and_then(|id| source::thread_provider(source, &remote_workspace.name, id));

    let source_commit = source::publish_branch(
        source,
        &remote_workspace.name,
        &format!(
            "Transfer {} before copying workspace",
            remote_workspace.name
        ),
        observe,
    )?;

    if let Some(dest) = clone_into {
        // Through the receiving daemon rather than a shell here, so the clone
        // is registered as a repository in the same step.
        target::clone_repository(target, &repository_url, dest, None, observe)?;
    }
    let reply = target.ask(ArchcarRequest::ImportWorkspaceFromRemote {
        repository_url: repository_url.clone(),
        branch: branch.unwrap_or_else(|| remote_workspace.branch.clone()),
        source_branch: Some(remote_workspace.branch),
        source_commit,
        base_ref: Some(remote_workspace.base_ref),
        name: name.or(Some(remote_workspace.name)),
        transcript,
        chat_title,
        provider,
    })?;
    let imported = match &reply {
        ArchcarResponse::WorkspaceImported {
            workspace,
            branch,
            thread_id,
            copied_messages,
            ..
        } => Imported {
            workspace: workspace.clone(),
            branch: branch.clone(),
            thread_id: *thread_id,
            copied_messages: *copied_messages,
        },
        ArchcarResponse::Error { message } => {
            return Err(target::import_refusal(None, &repository_url, message))
        }
        other => return Err(TransferError::unexpected("importing the workspace", other)),
    };
    observe(Event::Reply(Box::new(reply)));
    Ok(imported)
}

/// Move a workspace from `spec.source` to `spec.target`, chat and all.
///
/// `progress` is filled in as steps finish and is meaningful whether this
/// returns `Ok` or `Err`.
///
/// # Errors
/// Any [`TransferError`]. [`TransferError::left_everything_alone`] tells a
/// refusal that changed nothing from a failure part-way.
pub fn transfer(
    spec: Transfer<'_>,
    progress: &mut Progress,
    observe: Observer<'_>,
) -> Result<Moved> {
    different_daemons(spec.source, spec.target, observe)?;
    let Transfer {
        workspace,
        source,
        target,
        thread_id,
        name,
        branch,
        clone_into,
        force,
        pace,
    } = spec;

    let remote_workspace = source::find_workspace(source, workspace)?;
    let repository_url = source::repository_url(source, &remote_workspace.repository_name, true)?;
    let chats = source::chats(source, &remote_workspace.name)?;

    // Which chat moves, decided before anything is stopped: a mistyped
    // thread id must not cost an agent its turn. Explicit wins; otherwise
    // the most recently touched live chat, which is the one a person would
    // have been looking at.
    let moving = match thread_id {
        Some(id) => Some(
            chats
                .iter()
                .find(|chat| chat.thread_id == id)
                .ok_or_else(|| TransferError::ChatNotFound {
                    thread_id: id,
                    workspace: workspace.to_owned(),
                    machine: source.label.clone(),
                })?,
        ),
        None => chats.iter().max_by(|a, b| a.updated_at.cmp(&b.updated_at)),
    };

    // Step 1: stop. Before the push, because the branch about to be published
    // is the one an agent here is still writing.
    observe(Event::Step(Step::Stop));
    source::stop_sessions(source, workspace, &chats, force, observe)?;
    progress.sessions_stopped = true;

    // Read after the stop, so whatever the agent flushed on its way out is
    // part of the conversation the target picks up.
    let (transcript, chat_title, provider) = match moving {
        Some(chat) => {
            let (messages, title) = source::transcript(source, chat.thread_id)?;
            (messages, Some(title), Some(chat.provider.clone()))
        }
        None => (Vec::new(), None, None),
    };
    let moved_chat_title = chat_title.clone();

    // Step 2: publish. Commit any source changes first so the branch push
    // carries the full working tree.
    observe(Event::Step(Step::Publish));
    let source_commit = source::publish_branch(
        source,
        &remote_workspace.name,
        &format!("Transfer {} before moving workspace", remote_workspace.name),
        observe,
    )?;
    progress.pushed_commit.clone_from(&source_commit);

    // Step 3: create, on the target.
    observe(Event::Step(Step::Create));
    let (target_workspace, target_thread) = target::create(
        target,
        target::Spec {
            repository_url,
            branch: branch.unwrap_or_else(|| remote_workspace.branch.clone()),
            source_branch: remote_workspace.branch.clone(),
            source_commit: source_commit.clone(),
            base_ref: remote_workspace.base_ref.clone(),
            name: name.unwrap_or_else(|| remote_workspace.name.clone()),
            transcript: &transcript,
            chat_title,
            provider: provider.clone(),
            clone_into,
        },
        observe,
    )?;
    progress.target_workspace = Some(target_workspace.clone());
    progress.target_thread = target_thread;

    // Step 4: resume. Nothing is archived until this lands.
    observe(Event::Step(Step::Resume));
    let handover = resume::Handover {
        target,
        from_label: &source.label,
        workspace: &target_workspace,
        transcript: &transcript,
        commit: source_commit.as_deref(),
        pace,
    };
    match (target_thread, provider) {
        (Some(thread_id), Some(provider)) => {
            resume::on_target(&handover, thread_id, &provider, observe)?;
        }
        (_, None) => {
            // No chat moved, so there is no conversation to resume and
            // nothing to confirm. Say so rather than silently skipping a
            // named step.
            observe(Event::NoChatMoved {
                workspace: workspace.to_owned(),
                machine: target.label.clone(),
            });
        }
        // A live chat with nothing said in it yet. The import only seeds a
        // thread when there are messages to seed, so the target has none.
        // There is also nothing to recover; the chat is empty. Give the
        // target the thread and the continuation prompt the empty-transcript
        // rule already promises.
        (None, Some(provider)) if transcript.is_empty() => {
            let thread_id = target::create_thread(
                target,
                &target_workspace,
                &provider,
                moved_chat_title.as_deref().unwrap_or("Transferred chat"),
            )?;
            progress.target_thread = Some(thread_id);
            resume::on_target(&handover, thread_id, &provider, observe)?;
        }
        // A conversation with real history that was never seeded on the
        // target: an earlier attempt created the workspace and failed before
        // the chat. Creating a bare thread here would silently drop that
        // history, so refuse; removing the empty workspace there lets a
        // re-run seed it.
        (None, Some(_)) => {
            return Err(TransferError::ConversationMissing {
                target_workspace,
                target: target.label.clone(),
                workspace: workspace.to_owned(),
                source: source.label.clone(),
            })
        }
    }
    progress.message_delivered = true;

    // Step 5: retire. Reversible: the worktree stays on disk and restoring
    // the workspace brings it back.
    observe(Event::Step(Step::Retire));
    source::archive_workspace(source, &remote_workspace.name, observe)?;
    progress.source_archived = true;

    observe(Event::Moved {
        workspace: remote_workspace.name.clone(),
        from: source.label.clone(),
        to: target.label.clone(),
        target_workspace: target_workspace.clone(),
    });
    Ok(Moved {
        workspace: remote_workspace.name,
        target_workspace,
        target_thread: progress.target_thread,
    })
}

/// Refuse to move a workspace onto the daemon it is already on.
///
/// Identity, not the strings someone typed. An alias for this computer and
/// "local" are two address strings and one daemon; a move between them would
/// adopt the source workspace as its own target (the branch matches), hand
/// it the transfer message, and archive it, leaving a live session inside an
/// archived workspace.
fn different_daemons(
    source: &Endpoint<'_>,
    target: &Endpoint<'_>,
    observe: Observer<'_>,
) -> Result<()> {
    match (identity(source), identity(target)) {
        (Some(from), Some(to)) if from == to => Err(TransferError::SameDaemon {
            from: source.label.clone(),
            to: target.label.clone(),
        }),
        (Some(_), Some(_)) => Ok(()),
        // One end would not say who it is: a daemon from before it could.
        // Fall back to the addresses, which still catches the
        // identical-string case, and say the weaker check ran rather than
        // implying the stronger one did.
        _ => {
            observe(Event::IdentityUnverified {
                from: source.label.clone(),
                to: target.label.clone(),
            });
            if source.address == target.address {
                return Err(TransferError::SameAddress {
                    machine: source.label.clone(),
                });
            }
            Ok(())
        }
    }
}

/// What a daemon says it is, for telling two ends apart.
///
/// The reply comes out of the *serving* daemon's own paths, so its token
/// path and token are properties of that daemon and come back identical
/// however it was reached: a socket, a token-guarded port, or an ssh alias.
/// Configured addresses cannot do this; one daemon has as many of those as
/// someone has names for it.
///
/// `None` when the daemon will not answer, which means "unknown", not
/// "different". The pair is only ever compared, never shown: the token is a
/// credential.
fn identity(endpoint: &Endpoint<'_>) -> Option<String> {
    match endpoint.wire.send(ArchcarRequest::GetRemoteAccess) {
        Ok(ArchcarResponse::RemoteAccess {
            token, token_path, ..
        }) => {
            // Newline-separated: neither a path nor a generated token holds
            // one, so the pair cannot be made ambiguous by concatenation.
            Some(format!("{token_path}\n{token}"))
        }
        _ => None,
    }
}

/// A transcript as both ends compare it: role and text, in order.
fn spoken(transcript: &[ArchcarChatTranscriptMessage]) -> impl Iterator<Item = (&str, &str)> + '_ {
    transcript
        .iter()
        .map(|message| (message.role.as_str(), message.content.as_str()))
}
