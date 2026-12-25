//! New background task: a task an agent works on in its own workspace while
//! the person does something else.
//!
//! Electron hard-coded Codex and Claude as the two agents and took extras as
//! a comma-separated string. Here both lists come from the daemon.

mod view;

use std::collections::BTreeSet;

use archductor_core::archcar::protocol::ArchcarRequest;
use archductor_core::background_tasks::{BackgroundAgentSpec, StartBackgroundTask};
use rune::TextEdit;

use super::form::Submit;
use super::{Form as Open, Serial};
use crate::daemon::DaemonError;
use crate::state::AppState;
use crate::strings::dialogs::background_task as copy;

pub use view::view;

pub const KEY: &str = "background-task";

/// A field that failed its check before anything was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    Task,
    Agent,
}

pub struct Form {
    pub repository: String,
    pub task: TextEdit,
    /// The agent picked to run the task. `None` follows this device's
    /// choice for new chats.
    pub agent: Option<String>,
    /// The model picked with it. `None` is the one remembered for the
    /// agent, else the agent's default.
    pub model: Option<String>,
    /// More agents to run on the same task, by registry key.
    pub extra: BTreeSet<String>,
    pub run_checks: bool,
    pub open_pull_request: bool,
    pub draft: bool,
    pub invalid: Option<Invalid>,
    pub submit: Submit,
}

impl Form {
    /// Checks on, pull request off, draft on: the daemon's own defaults.
    #[must_use]
    pub fn new(repository: &str) -> Self {
        Self {
            repository: repository.to_owned(),
            task: TextEdit::new(""),
            agent: None,
            model: None,
            extra: BTreeSet::new(),
            run_checks: true,
            open_pull_request: false,
            draft: true,
            invalid: None,
            submit: Submit::Idle,
        }
    }
}

pub enum Msg {
    /// An agent and one of its models, picked together.
    Pick {
        agent: String,
        model: Option<String>,
    },
    ToggleExtra(String),
    ToggleChecks,
    TogglePullRequest,
    ToggleDraft,
    Submit,
    Answered(Serial, Result<(), DaemonError>),
}

pub fn form_mut(app: &mut AppState) -> Option<&mut Form> {
    match &mut app.screens.dialogs.form {
        Some(Open::BackgroundTask(form)) => Some(form),
        _ => None,
    }
}

/// The agent that runs the task and the model it starts on: the pair
/// picked, else what this device's new chats use, else the first agent that
/// can work unattended on its default model.
#[must_use]
pub fn agent(app: &AppState, form: &Form) -> Option<(String, Option<String>)> {
    app.screens.dialogs.agents.chosen(
        form.agent.as_deref(),
        form.model.as_deref(),
        app.prefs.chat.default_model.as_ref(),
    )
}

/// The request the form would send.
pub fn request(form: &Form, agent: Option<(String, Option<String>)>) -> Result<ArchcarRequest, Invalid> {
    let prompt = form.task.text.trim();
    if prompt.is_empty() {
        return Err(Invalid::Task);
    }
    let (provider, model) = agent.ok_or(Invalid::Agent)?;
    let extra_agents = form
        .extra
        .iter()
        .filter(|extra| **extra != provider)
        .map(|extra| BackgroundAgentSpec {
            provider: extra.clone(),
            prompt: None,
        })
        .collect();
    Ok(ArchcarRequest::StartBackgroundTask {
        input: StartBackgroundTask {
            repository: form.repository.clone(),
            prompt: prompt.to_owned(),
            title: None,
            workspace_name: None,
            branch: None,
            base_ref: None,
            provider,
            model,
            run_checks: form.run_checks,
            open_pr: form.open_pull_request,
            draft_pr: form.draft,
            extra_agents,
        },
    })
}

pub fn update(app: &mut AppState, msg: Msg) {
    let serial = app.screens.dialogs.serial();
    match msg {
        Msg::Submit => submit(app, serial),
        Msg::Answered(asked, outcome) => answered(app, asked, outcome),
        change => {
            let Some(form) = form_mut(app) else { return };
            match change {
                Msg::Pick { agent, model } => {
                    form.extra.remove(&agent);
                    form.agent = Some(agent);
                    form.model = model;
                    if form.invalid == Some(Invalid::Agent) {
                        form.invalid = None;
                    }
                }
                Msg::ToggleExtra(agent) => {
                    if !form.extra.remove(&agent) {
                        form.extra.insert(agent);
                    }
                }
                Msg::ToggleChecks => form.run_checks = !form.run_checks,
                Msg::TogglePullRequest => form.open_pull_request = !form.open_pull_request,
                Msg::ToggleDraft => form.draft = !form.draft,
                Msg::Submit | Msg::Answered(..) => {}
            }
        }
    }
}

fn submit(app: &mut AppState, serial: Serial) {
    let agent = match &app.screens.dialogs.form {
        Some(Open::BackgroundTask(form)) => agent(app, form),
        _ => return,
    };
    let Some(form) = form_mut(app) else { return };
    if form.submit.is_busy() {
        return;
    }
    let request = match request(form, agent) {
        Ok(request) => request,
        Err(invalid) => {
            form.invalid = Some(invalid);
            return;
        }
    };
    form.invalid = None;
    form.submit = Submit::Busy;
    app.daemon.clone().request(request, move |app, response| {
        update(app, Msg::Answered(serial, response.map(|_| ())));
    });
}

fn answered(app: &mut AppState, serial: Serial, outcome: Result<(), DaemonError>) {
    match outcome {
        Ok(()) => super::succeeded(app, serial, KEY, copy::STARTED),
        Err(error) if super::showing(app, serial, KEY) => {
            if let Some(form) = form_mut(app) {
                form.submit = Submit::Failed(error.to_string());
            }
        }
        Err(error) => super::failed_unseen(app, copy::WHAT, &error),
    }
}
