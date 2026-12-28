//! New workspace: from a prompt, a branch, a GitHub issue or pull request,
//! or a Linear issue.

mod source;
mod submit;
mod view;

use std::path::PathBuf;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::TextEdit;

use super::form::Submit;
use super::picker::Fetch;
use super::{Form as Open, Serial, agents};
use crate::daemon::DaemonError;
use crate::domain::models;
use crate::expect_response;
use crate::os::github::{self, WorkItem};
use crate::state::{AppState, Route};
use crate::strings::dialogs::{github as github_copy, new_workspace as copy};
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update;

pub use source::{Source, WorkRef};
pub use submit::Created;
pub use view::view;

pub const KEY: &str = "new-workspace";

/// A field that failed its check before anything was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    /// No issue or pull request is selected.
    Work,
    /// The Linear issue's identifier is blank.
    Issue,
}

pub struct Form {
    pub repository: String,
    pub source: Source,
    /// The prompt: what the agent is asked to do.
    pub task: TextEdit,
    /// The agent picked for the first message, by its registry key. `None`
    /// until the person picks: the preferred one is used.
    pub agent: Option<String>,
    /// The model picked for the first message. `None` until the person
    /// picks: the remembered one, or the agent's default, is used.
    pub model: Option<String>,
    pub name: TextEdit,
    pub branch: TextEdit,
    pub base: TextEdit,
    pub branches: Fetch<String>,
    pub filter: TextEdit,
    pub work: Fetch<WorkItem>,
    pub selected: Option<WorkRef>,
    /// The Linear issue's identifier.
    pub issue: TextEdit,
    pub invalid: Option<Invalid>,
    pub submit: Submit,
    /// What the button sent last.
    attempt: Option<submit::Attempt>,
}

impl Form {
    #[must_use]
    pub fn new(repository: &str) -> Self {
        Self {
            repository: repository.to_owned(),
            source: Source::default(),
            task: TextEdit::new(""),
            agent: None,
            model: None,
            name: TextEdit::new(""),
            branch: TextEdit::new(""),
            base: TextEdit::new(""),
            branches: Fetch::Idle,
            filter: TextEdit::new(""),
            work: Fetch::Idle,
            selected: None,
            issue: TextEdit::new(""),
            invalid: None,
            submit: Submit::Idle,
            attempt: None,
        }
    }
}

pub enum Msg {
    Show(Source),
    /// An agent and one of its models, picked together.
    Pick {
        agent: String,
        model: Option<String>,
    },
    Base(String),
    Branches(Serial, Result<Vec<String>, DaemonError>),
    Work(Serial, Result<Vec<WorkItem>, String>),
    ReloadWork,
    Select(Option<WorkRef>),
    Submit,
    Answered(Serial, Result<Created, DaemonError>),
}

pub fn form(app: &AppState) -> Option<&Form> {
    match &app.screens.dialogs.form {
        Some(Open::NewWorkspace(form)) => Some(form),
        _ => None,
    }
}

pub fn form_mut(app: &mut AppState) -> Option<&mut Form> {
    match &mut app.screens.dialogs.form {
        Some(Open::NewWorkspace(form)) => Some(form),
        _ => None,
    }
}

/// The dialog just opened: read what its pickers offer.
pub fn on_open(app: &mut AppState) {
    agents::load(app);
    let serial = app.screens.dialogs.serial();
    let Some(form) = form_mut(app) else { return };
    form.branches = Fetch::Loading;
    let repository = form.repository.clone();
    app.daemon.clone().request(
        ArchcarRequest::ListRepositoryBranches { repository },
        move |app, response| {
            let branches = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::RepositoryBranches { branches, .. } => branches)
            });
            update(app, Msg::Branches(serial, branches));
        },
    );
}

/// The agent the first message goes to, and the model it runs: the one
/// picked here, else the one this device's new chats use when it is that
/// agent's, else the agent's default. The dialog shows exactly this pair.
#[must_use]
pub fn first_message_agent(app: &AppState, form: &Form) -> Option<(String, Option<String>)> {
    let remembered = app.prefs.chat.default_model.as_ref();
    let agents = &app.screens.dialogs.agents;
    let agent = match form.agent.as_deref() {
        Some(picked) => agents.named(picked),
        None => agents.preferred(remembered.map(|choice| choice.agent.as_str())),
    }?;
    let model = form
        .model
        .as_deref()
        .or_else(|| {
            remembered
                .filter(|choice| choice.agent == agent.key)
                .map(|choice| choice.model.as_str())
        })
        .map(str::to_owned)
        .or_else(|| models::default_model(&agent.key).map(|model| model.id.clone()));
    Some((agent.key.clone(), model))
}

pub fn update(app: &mut AppState, msg: Msg) {
    let serial = app.screens.dialogs.serial();
    match msg {
        Msg::Show(source) => {
            let Some(form) = form_mut(app) else { return };
            form.source = source;
            form.invalid = None;
            form.submit = Submit::Idle;
            // Asked lazily: most workspaces never start from GitHub, and the
            // list costs two runs of GitHub's tool.
            if source == Source::Github && form.work == Fetch::Idle {
                list_work(app, serial);
            }
        }
        Msg::Pick { agent, model } => {
            if let Some(form) = form_mut(app) {
                form.agent = Some(agent);
                form.model = model;
            }
        }
        Msg::Base(branch) => {
            if let Some(form) = form_mut(app) {
                form.base = TextEdit::new(&branch);
            }
        }
        Msg::Branches(asked, branches) => {
            if asked != serial {
                return;
            }
            let Some(form) = form_mut(app) else { return };
            // The base can always be typed, so a list that did not load is
            // not worth an error: the picker is simply left out.
            form.branches = Fetch::Ready(branches.unwrap_or_default());
        }
        Msg::ReloadWork => list_work(app, serial),
        Msg::Work(asked, listed) => {
            if asked != serial {
                return;
            }
            let Some(form) = form_mut(app) else { return };
            form.work = match listed {
                Ok(items) => Fetch::Ready(items),
                Err(reason) => Fetch::Failed(reason),
            };
        }
        Msg::Select(selected) => {
            let Some(form) = form_mut(app) else { return };
            form.selected = selected;
            form.invalid = None;
        }
        Msg::Submit => submit_form(app, serial),
        Msg::Answered(asked, outcome) => answered(app, asked, outcome),
    }
}

fn list_work(app: &mut AppState, serial: Serial) {
    let Some(form) = form(app) else { return };
    if source::github_block(app, form).is_some() {
        return;
    }
    let Some(root) = source::repository_root(app, form).map(PathBuf::from) else {
        return;
    };
    if let Some(form) = form_mut(app) {
        form.work = Fetch::Loading;
    }
    crate::os::run(
        app,
        move |host| github::list_work(host, &root),
        move |app, listed| {
            let listed = listed.map_err(|error| github_copy::problem(&error));
            update(app, Msg::Work(serial, listed));
        },
    );
}

fn submit_form(app: &mut AppState, serial: Serial) {
    let Some(form) = form(app) else { return };
    if form.submit.is_busy() {
        return;
    }
    let plan = submit::plan(form, first_message_agent(app, form));
    let Some(form) = form_mut(app) else { return };
    let plan = match plan {
        Ok(plan) => plan,
        Err(invalid) => {
            form.invalid = Some(invalid);
            return;
        }
    };
    form.invalid = None;
    form.submit = Submit::Busy;
    let attempt = submit::Attempt::of(plan, form.attempt.take());
    form.attempt = Some(attempt.clone());
    app.daemon.clone().run(
        move |transport| submit::run(transport, attempt),
        move |app, outcome| update(app, Msg::Answered(serial, outcome)),
    );
}

fn answered(app: &mut AppState, serial: Serial, outcome: Result<Created, DaemonError>) {
    match outcome {
        Ok(created) => {
            super::succeeded(app, serial, KEY, copy::CREATED);
            if let Some(warning) = &created.warning {
                overlay::toast(app, Toast::warning(warning));
            }
            if created.first_message_lost {
                overlay::toast(app, Toast::warning(copy::FIRST_MESSAGE_NOT_SENT));
            }
            let route = Route::Workspace { name: created.name };
            update::update(app, update::Msg::Navigate(route));
        }
        Err(error) if super::showing(app, serial, KEY) => {
            if let Some(form) = form_mut(app) {
                form.submit = Submit::Failed(error.to_string());
            }
        }
        Err(error) => super::failed_unseen(app, copy::WHAT, &error),
    }
}
