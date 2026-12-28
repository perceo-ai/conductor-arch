//! Turning the form into requests, and sending them.
//!
//! A prompt is one request the daemon answers at once. One older than that
//! request takes several round trips: create the workspace, open a chat,
//! start its agent session and queue the first message. Either way it is one
//! job off the UI thread.

use archductor_core::archcar::protocol::{ArchcarInputKind, ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;
use archductor_core::workspace::SessionHarnessOptions;
use archductor_core::workspace_start::{WorkspaceFirstMessage, new_request_id};

use super::source::{Source, WorkRef};
use super::{Form, Invalid};
use crate::daemon::{DaemonError, Transport};
use crate::expect_response;
use crate::os::github::WorkKind;
use crate::strings::dialogs::new_workspace as copy;

/// A workspace the daemon made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub name: String,
    /// The base could not be refreshed from the remote, so the workspace
    /// started from the last copy fetched.
    pub warning: Option<String>,
    /// The workspace exists, but its first message did not reach an agent.
    pub first_message_lost: bool,
}

/// The first message of a prompt workspace, and who gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstMessage {
    pub text: String,
    /// The agent's key in the daemon's registry.
    pub agent: String,
    /// The model this device's new chats use, when it belongs to `agent`.
    pub model: Option<String>,
}

/// Everything one press of the button sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub create: ArchcarRequest,
    pub first_message: Option<FirstMessage>,
}

/// A plan that was sent, and the name it was sent under.
///
/// An answer can get lost while the workspace is made. Pressing the button
/// again sends the same name, and the daemon answers with that workspace
/// instead of making another. A changed form is a new request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub plan: Plan,
    pub request_id: String,
}

impl Attempt {
    /// `plan` under the name it had in `last`, or a new one.
    #[must_use]
    pub fn of(plan: Plan, last: Option<Self>) -> Self {
        match last {
            Some(last) if last.plan == plan => last,
            _ => Self {
                plan,
                request_id: new_request_id(),
            },
        }
    }
}

impl Plan {
    /// The one request that does it all, for a workspace with a first message.
    fn start(&self, request_id: &str) -> Option<ArchcarRequest> {
        let message = self.first_message.as_ref()?;
        let ArchcarRequest::CreateWorkspace {
            repository,
            name,
            branch,
            base_ref,
        } = &self.create
        else {
            return None;
        };
        Some(ArchcarRequest::StartWorkspace {
            repository: repository.clone(),
            name: name.clone(),
            branch: branch.clone(),
            base_ref: base_ref.clone(),
            first_message: Some(WorkspaceFirstMessage {
                text: message.text.clone(),
                kind: SessionKind::new(&message.agent),
                model: message.model.clone(),
            }),
            request_id: Some(request_id.to_owned()),
        })
    }
}

fn optional(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_owned())
}

/// What the form asks for, or the field that stops it. `agent` is the agent
/// chosen for the first message, with its remembered model.
pub fn plan(form: &Form, agent: Option<(String, Option<String>)>) -> Result<Plan, Invalid> {
    let repository = form.repository.clone();
    let create = match form.source {
        // Blank name and branch: the daemon picks a codename and the agent
        // renames both from its first reply.
        Source::Prompt => ArchcarRequest::CreateWorkspace {
            repository,
            name: String::new(),
            branch: String::new(),
            base_ref: None,
        },
        Source::Branch => ArchcarRequest::CreateWorkspace {
            repository,
            name: form.name.text.trim().to_owned(),
            branch: form.branch.text.trim().to_owned(),
            base_ref: optional(&form.base.text),
        },
        Source::Github => match form.selected.ok_or(Invalid::Work)? {
            WorkRef {
                kind: WorkKind::Issue,
                number,
            } => ArchcarRequest::CreateWorkspaceFromIssue {
                repository,
                issue_number: number,
                branch_prefix: None,
            },
            WorkRef {
                kind: WorkKind::PullRequest,
                number,
            } => ArchcarRequest::CreateWorkspaceFromPullRequest {
                repository,
                pr_number: number,
                name: None,
                branch: None,
            },
        },
        Source::Linear => ArchcarRequest::CreateWorkspaceFromLinear {
            repository,
            issue_id: optional(&form.issue.text).ok_or(Invalid::Issue)?,
            name: None,
            branch: None,
            base_ref: None,
        },
    };
    let first_message = match (form.source, optional(&form.task.text), agent) {
        (Source::Prompt, Some(text), Some((agent, model))) => Some(FirstMessage {
            text,
            agent,
            model,
        }),
        _ => None,
    };
    Ok(Plan {
        create,
        first_message,
    })
}

/// Run the plan against the daemon. Blocks: call it from `daemon.run`.
///
/// A workspace with a first message comes back as soon as it is recorded: the
/// daemon makes it, and holds the message until it is ready.
///
/// # Errors
/// When the workspace was not created. A first message that fails after the
/// workspace exists is not an error: the workspace is reported, with
/// `first_message_lost` set.
pub fn run(transport: &dyn Transport, attempt: Attempt) -> Result<Created, DaemonError> {
    let Attempt { plan, request_id } = attempt;
    if let Some(start) = plan.start(&request_id) {
        let answer = match transport.send(start.clone()) {
            // Either it is older than this request, or it went away in the
            // middle of it. One that knows a request of the same age is not
            // older, and gives the same answer to the same request.
            Err(DaemonError::NotKnown) => match transport.send(ArchcarRequest::GetDiskCare) {
                Err(DaemonError::NotKnown) => None,
                Ok(_) | Err(DaemonError::Refused(_)) => Some(transport.send(start)),
                Err(error) => Some(Err(error)),
            },
            answer => Some(answer),
        };
        if let Some(answer) = answer {
            return expect_response!(
                answer?,
                ArchcarResponse::WorkspaceStarted { name, .. } => Created {
                    name,
                    warning: None,
                    first_message_lost: false,
                }
            );
        }
    }
    let response = transport.send(plan.create)?;
    let (name, warning) = expect_response!(
        response,
        ArchcarResponse::WorkspaceCreated { name, warning } => (name, warning)
    )?;
    let first_message_lost = match plan.first_message {
        Some(message) => send_first_message(transport, &name, message).is_err(),
        None => false,
    };
    Ok(Created {
        name,
        warning,
        first_message_lost,
    })
}

fn send_first_message(
    transport: &dyn Transport,
    workspace: &str,
    message: FirstMessage,
) -> Result<(), DaemonError> {
    let kind = SessionKind::new(&message.agent);
    let response = transport.send(ArchcarRequest::CreateChatThread {
        workspace: workspace.to_owned(),
        provider: message.agent,
        title: copy::FIRST_CHAT.to_owned(),
    })?;
    let thread_id =
        expect_response!(response, ArchcarResponse::ChatThreadCreated { thread } => thread.id)?;
    transport.send(ArchcarRequest::EnsureChatThreadSession {
        workspace: workspace.to_owned(),
        thread_id,
        kind,
        harness: Some(SessionHarnessOptions {
            model: message.model,
            ..SessionHarnessOptions::default()
        }),
    })?;
    transport.send(ArchcarRequest::QueueChatInput {
        thread_id,
        input: message.text,
        visible_input: None,
        kind: ArchcarInputKind::User,
        session_kind: kind,
        verbatim: false,
        from_agent: false,
    })?;
    Ok(())
}
