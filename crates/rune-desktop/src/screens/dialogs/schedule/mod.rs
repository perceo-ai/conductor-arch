//! A schedule: what an agent is told, when, and where. The same form makes a
//! new one and changes one there is.

#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};
use archductor_core::schedules::{Schedule, ScheduleSpec, Target, Weekday, When};
use rune::TextEdit;

use super::form::Submit;
use super::picker::Fetch;
use super::{Form as Open, Serial};
use crate::daemon::DaemonError;
use crate::domain::Lifecycle;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::schedules::editor as copy;

pub use view::view;

pub const KEY: &str = "schedule";

/// The agents a schedule can start. The service takes no others.
const AGENTS: [&str; 2] = ["claude", "codex"];

/// A field that failed its check before anything was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    Prompt,
    Name,
    Days,
    Repository,
    Agent,
    Chat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Every {
    Hour,
    Day,
    Weekday,
    Week,
}

impl Every {
    pub const ALL: [Self; 4] = [Self::Hour, Self::Day, Self::Weekday, Self::Week];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    NewWorkspace,
    Chat,
}

impl Place {
    pub const ALL: [Self; 2] = [Self::NewWorkspace, Self::Chat];
}

pub struct Form {
    /// The schedule being changed. `None` makes a new one.
    pub was: Option<Box<Schedule>>,
    pub prompt: TextEdit,
    pub name: TextEdit,
    pub every: Every,
    pub days: BTreeSet<Weekday>,
    pub hour: u8,
    pub minute: u8,
    pub place: Place,
    /// `None` is the first repository there is in a new schedule, and in
    /// another that its repository was removed.
    pub repository: Option<String>,
    /// The agent picked, with its model. `None` follows this device's choice
    /// for new chats.
    pub agent: Option<(String, Option<String>)>,
    pub draft_pr: bool,
    /// The workspace whose chats are offered.
    pub workspace: Option<String>,
    pub chats: Fetch<ArchcarChatThread>,
    pub chat: Option<i64>,
    pub invalid: Option<Invalid>,
    pub submit: Submit,
}

impl Form {
    #[must_use]
    pub fn new(was: Option<Box<Schedule>>) -> Self {
        let mut form = Self {
            was: None,
            prompt: TextEdit::new(""),
            name: TextEdit::new(""),
            every: Every::Weekday,
            days: BTreeSet::from([Weekday::Monday]),
            hour: 9,
            minute: 0,
            place: Place::NewWorkspace,
            repository: None,
            agent: None,
            draft_pr: false,
            workspace: None,
            chats: Fetch::Idle,
            chat: None,
            invalid: None,
            submit: Submit::Idle,
        };
        if let Some(was) = was {
            form.take(&was.spec);
            form.was = Some(was);
        }
        form
    }

    /// Fill in what a schedule says.
    fn take(&mut self, spec: &ScheduleSpec) {
        self.prompt = TextEdit::new(&spec.prompt);
        self.name = TextEdit::new(&spec.name);
        match &spec.when {
            When::Hour { minute } => {
                self.every = Every::Hour;
                self.minute = *minute;
            }
            When::Day { hour, minute } => {
                self.every = Every::Day;
                (self.hour, self.minute) = (*hour, *minute);
            }
            When::Weekday { hour, minute } => {
                self.every = Every::Weekday;
                (self.hour, self.minute) = (*hour, *minute);
            }
            When::Week { days, hour, minute } => {
                self.every = Every::Week;
                self.days = days.iter().copied().collect();
                (self.hour, self.minute) = (*hour, *minute);
            }
        }
        match &spec.target {
            Target::NewWorkspace {
                repository,
                provider,
                model,
                draft_pr,
            } => {
                // Empty when the repository was removed since.
                self.repository = Some(repository.clone()).filter(|name| !name.is_empty());
                self.agent = Some((provider.clone(), model.clone()));
                self.draft_pr = *draft_pr;
            }
            Target::Chat { thread_id } => {
                self.place = Place::Chat;
                self.chat = Some(*thread_id);
            }
        }
    }

    #[must_use]
    pub fn when(&self) -> When {
        let (hour, minute) = (self.hour, self.minute);
        match self.every {
            Every::Hour => When::Hour { minute },
            Every::Day => When::Day { hour, minute },
            Every::Weekday => When::Weekday { hour, minute },
            Every::Week => When::Week {
                days: self.days.iter().copied().collect(),
                hour,
                minute,
            },
        }
    }
}

pub enum Msg {
    Every(Every),
    ToggleDay(Weekday),
    Hour(u8),
    Minute(u8),
    Place(Place),
    Repository(String),
    /// An agent and one of its models, picked together.
    Pick(String, Option<String>),
    ToggleDraft,
    Workspace(String),
    /// The chats of a workspace came back.
    Chats(Serial, String, Result<Vec<ArchcarChatThread>, DaemonError>),
    Chat(i64),
    Submit,
    Answered(Serial, Result<(), DaemonError>),
}

pub fn form_mut(app: &mut AppState) -> Option<&mut Form> {
    match &mut app.screens.dialogs.form {
        Some(Open::Schedule(form)) => Some(form),
        _ => None,
    }
}

/// The repository the form is on: the one picked, else the first. A schedule
/// there is never moves to another one unless the person picks it.
#[must_use]
pub fn repository(app: &AppState, form: &Form) -> Option<String> {
    if form.repository.is_some() || form.was.is_some() {
        return form.repository.clone();
    }
    let first = app.inventory.repositories().first();
    first.map(|repository| repository.name.clone())
}

/// The agent that runs the prompt and its model: the pair picked, else what
/// this device's new chats use, else the first a schedule can start.
#[must_use]
pub fn agent(app: &AppState, form: &Form) -> Option<(String, Option<String>)> {
    let agents = &app.screens.dialogs.agents;
    if let Some((agent, model)) = &form.agent {
        // As it stands: a schedule without a model keeps following its
        // agent's own default.
        return agents
            .named(agent)
            .is_some()
            .then(|| (agent.clone(), model.clone()));
    }
    let remembered = app.prefs.chat.default_model.as_ref();
    let remembered = remembered.filter(|choice| AGENTS.contains(&choice.agent.as_str()));
    let first = agents
        .managed()
        .map(|agent| agent.key.as_str())
        .find(|key| AGENTS.contains(key))?;
    agents
        .chosen(
            remembered.map(|choice| choice.agent.as_str()),
            None,
            remembered,
        )
        .filter(|_| remembered.is_some())
        .or_else(|| agents.chosen(Some(first), None, None))
}

/// The request the form would send.
pub fn request(app: &AppState, form: &Form) -> Result<ArchcarRequest, Invalid> {
    let (prompt, name) = (form.prompt.text.trim(), form.name.text.trim());
    if prompt.is_empty() {
        return Err(Invalid::Prompt);
    }
    if name.is_empty() {
        return Err(Invalid::Name);
    }
    if form.every == Every::Week && form.days.is_empty() {
        return Err(Invalid::Days);
    }
    let target = match form.place {
        Place::NewWorkspace => {
            let repository = repository(app, form).ok_or(Invalid::Repository)?;
            let (provider, model) = agent(app, form).ok_or(Invalid::Agent)?;
            Target::NewWorkspace {
                repository,
                provider,
                model,
                draft_pr: form.draft_pr,
            }
        }
        Place::Chat => Target::Chat {
            thread_id: form.chat.ok_or(Invalid::Chat)?,
        },
    };
    let spec = ScheduleSpec {
        name: name.to_owned(),
        prompt: prompt.to_owned(),
        when: form.when(),
        target,
    };
    Ok(match &form.was {
        Some(was) => ArchcarRequest::EditSchedule {
            schedule_id: was.id,
            spec,
        },
        None => ArchcarRequest::CreateSchedule { spec },
    })
}

/// What the form needs once it is on screen.
pub fn on_open(app: &mut AppState) {
    super::agents::load(app);
    // The service names the chat and its workspace in one text.
    let place = match &app.screens.dialogs.form {
        Some(Open::Schedule(form)) if form.chat.is_some() => {
            form.was.as_ref().map(|was| was.place.clone())
        }
        _ => None,
    };
    let workspace = place.and_then(|place| {
        app.inventory
            .workspaces()
            .iter()
            .filter(|workspace| place.ends_with(&format!(" in {}", workspace.name)))
            .max_by_key(|workspace| workspace.name.len())
            .map(|workspace| workspace.name.clone())
    });
    if let Some(workspace) = workspace {
        read_chats(app, workspace);
    }
}

/// The workspaces whose chats can take a message.
pub fn workspaces(app: &AppState) -> impl Iterator<Item = &str> {
    app.inventory
        .workspaces()
        .iter()
        .filter(|workspace| workspace.lifecycle == Lifecycle::Active)
        .map(|workspace| workspace.name.as_str())
}

pub fn update(app: &mut AppState, msg: Msg) {
    let serial = app.screens.dialogs.serial();
    match msg {
        Msg::Submit => submit(app, serial),
        Msg::Answered(asked, outcome) => answered(app, asked, outcome),
        Msg::Workspace(name) => {
            let Some(form) = form_mut(app) else { return };
            if form.workspace.as_ref() != Some(&name) {
                form.chat = None;
                read_chats(app, name);
            }
        }
        Msg::Chats(asked, workspace, outcome) => {
            if asked != serial {
                return;
            }
            let Some(form) = form_mut(app) else { return };
            // Another workspace was picked meanwhile.
            if form.workspace.as_ref() == Some(&workspace) {
                form.chats = match outcome {
                    Ok(chats) => Fetch::Ready(chats),
                    Err(DaemonError::Superseded) => Fetch::Idle,
                    Err(error) => Fetch::Failed(error.to_string()),
                };
            }
        }
        change => {
            let Some(form) = form_mut(app) else { return };
            // Whatever was wrong is being put right.
            form.invalid = None;
            match change {
                Msg::Every(every) => form.every = every,
                Msg::ToggleDay(day) => {
                    if !form.days.remove(&day) {
                        form.days.insert(day);
                    }
                }
                Msg::Hour(hour) => form.hour = hour,
                Msg::Minute(minute) => form.minute = minute,
                Msg::Place(place) => form.place = place,
                Msg::Repository(name) => form.repository = Some(name),
                Msg::Pick(agent, model) => form.agent = Some((agent, model)),
                Msg::ToggleDraft => form.draft_pr = !form.draft_pr,
                Msg::Chat(chat) => form.chat = Some(chat),
                Msg::Workspace(_) | Msg::Chats(..) | Msg::Submit | Msg::Answered(..) => {}
            }
        }
    }
}

fn read_chats(app: &mut AppState, workspace: String) {
    let serial = app.screens.dialogs.serial();
    let Some(form) = form_mut(app) else { return };
    form.workspace = Some(workspace.clone());
    form.chats = Fetch::Loading;
    let request = ArchcarRequest::ListChatThreads {
        workspace: workspace.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let chats = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreads { threads, .. } => threads)
        });
        update(app, Msg::Chats(serial, workspace, chats));
    });
}

fn submit(app: &mut AppState, serial: Serial) {
    let request = match &app.screens.dialogs.form {
        Some(Open::Schedule(form)) if !form.submit.is_busy() => request(app, form),
        _ => return,
    };
    let Some(form) = form_mut(app) else { return };
    let request = match request {
        Ok(request) => request,
        Err(invalid) => {
            form.invalid = Some(invalid);
            return;
        }
    };
    form.invalid = None;
    form.submit = Submit::Busy;
    app.daemon.request(request, move |app, response| {
        update(app, Msg::Answered(serial, response.map(|_| ())));
    });
}

fn answered(app: &mut AppState, serial: Serial, outcome: Result<(), DaemonError>) {
    match outcome {
        // The page reads the list again when the service says it changed.
        Ok(()) => {
            let changed = form_mut(app).is_some_and(|form| form.was.is_some());
            let said = if changed { copy::SAVED } else { copy::CREATED };
            super::succeeded(app, serial, KEY, said);
        }
        Err(error) if super::showing(app, serial, KEY) => {
            if let Some(form) = form_mut(app) {
                form.submit = Submit::Failed(error.to_string());
            }
        }
        Err(error) => super::failed_unseen(app, copy::WHAT, &error),
    }
}
