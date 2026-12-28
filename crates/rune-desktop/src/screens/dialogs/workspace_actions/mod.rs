//! Workspace actions: rename, duplicate, branch operations, linked folders,
//! the default agent, archive and delete.
//!
//! The dialog stays open after the small changes (a branch, a link, the
//! agent) so several can be made in a row, and closes after the ones that
//! change what it is about (rename, duplicate, archive, delete).

mod action;
mod sections;
mod view;

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarLinkedDirectory, ArchcarRequest, ArchcarResponse,
};
use rune::TextEdit;

use super::picker::Fetch;
use super::{Form as Open, Serial, agents};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::dialogs::workspace_actions as copy;
use crate::ui::{archive, overlay};
use crate::ui::toast::Toast;
use crate::update;

pub use action::{Action, Invalid, Section};
pub use view::view;

pub const KEY: &str = "workspace-actions";

pub struct Form {
    pub workspace: String,
    pub rename: TextEdit,
    pub duplicate: TextEdit,
    pub branch: TextEdit,
    /// The workspace picked to link a folder from.
    pub link_target: Option<String>,
    pub links: Fetch<ArchcarLinkedDirectory>,
    /// The agent picked as the default, by its registry key.
    pub agent: Option<String>,
    /// The action that is running. One at a time.
    pub busy: Option<Action>,
    pub invalid: Option<Invalid>,
    /// What the background service refused, and which section asked.
    pub failed: Option<(Section, String)>,
}

impl Form {
    #[must_use]
    pub fn new(workspace: &str) -> Self {
        Self {
            workspace: workspace.to_owned(),
            rename: TextEdit::new(workspace),
            duplicate: TextEdit::new(copy::copy_name(workspace)),
            branch: TextEdit::new(""),
            link_target: None,
            links: Fetch::Idle,
            agent: None,
            busy: None,
            invalid: None,
            failed: None,
        }
    }

    #[must_use]
    pub fn failure(&self, section: Section) -> Option<&str> {
        self.failed
            .as_ref()
            .filter(|(failed, _)| *failed == section)
            .map(|(_, reason)| reason.as_str())
    }
}

pub enum Msg {
    /// A button was pressed. Destructive actions ask first.
    Run(Action),
    /// The person confirmed a destructive action.
    Confirmed(Action),
    LinkTarget(String),
    Agent(String),
    Links(Serial, Result<Vec<ArchcarLinkedDirectory>, DaemonError>),
    Answered(Serial, Action, Result<(), DaemonError>),
}

pub fn form_mut(app: &mut AppState) -> Option<&mut Form> {
    match &mut app.screens.dialogs.form {
        Some(Open::WorkspaceActions(form)) => Some(form),
        _ => None,
    }
}

pub fn on_open(app: &mut AppState) {
    agents::load(app);
    load_links(app);
}

/// A rename announced by the daemon, from here or anywhere else: keep the
/// open dialog pointed at the same workspace.
pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    let ArchcarEvent::WorkspaceRenamed { old_name, new_name } = event else {
        return;
    };
    if let Some(form) = form_mut(app)
        && form.workspace == *old_name
    {
        form.workspace.clone_from(new_name);
    }
}

fn load_links(app: &mut AppState) {
    let serial = app.screens.dialogs.serial();
    let Some(form) = form_mut(app) else { return };
    if form.links == Fetch::Idle {
        form.links = Fetch::Loading;
    }
    let workspace = form.workspace.clone();
    app.daemon.clone().request(
        ArchcarRequest::ListLinkedDirectories { workspace },
        move |app, response| {
            let links = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::LinkedDirectories { directories, .. } => directories)
            });
            update(app, Msg::Links(serial, links));
        },
    );
}

pub fn update(app: &mut AppState, msg: Msg) {
    let serial = app.screens.dialogs.serial();
    match msg {
        Msg::Run(action) => run(app, action),
        Msg::Confirmed(action) => send(app, serial, action),
        Msg::LinkTarget(target) => {
            if let Some(form) = form_mut(app) {
                form.link_target = Some(target);
            }
        }
        Msg::Agent(agent) => {
            if let Some(form) = form_mut(app) {
                form.agent = Some(agent);
            }
        }
        Msg::Links(asked, links) => {
            if asked != serial {
                return;
            }
            let Some(form) = form_mut(app) else { return };
            form.links = match links {
                Ok(links) => Fetch::Ready(links),
                Err(DaemonError::Superseded) => Fetch::Idle,
                Err(error) => Fetch::Failed(error.to_string()),
            };
        }
        Msg::Answered(asked, action, outcome) => answered(app, asked, &action, outcome),
    }
}

/// Archive the workspace the dialog is about, the way every other place
/// does, and be done with the dialog.
fn put_away(app: &mut AppState) {
    if let Some(workspace) = form_mut(app).map(|form| form.workspace.clone()) {
        super::close(app);
        archive::archive(app, &workspace, None);
    }
}

/// Check the action's field, then send it, asking first when it discards
/// something.
fn run(app: &mut AppState, action: Action) {
    let serial = app.screens.dialogs.serial();
    let Some(form) = form_mut(app) else { return };
    if form.busy.is_some() {
        return;
    }
    if let Err(invalid) = action.request(form) {
        form.invalid = Some(invalid);
        return;
    }
    form.invalid = None;
    match action.confirmation(form) {
        Some(prompt) => overlay::ask(app, prompt),
        None => send(app, serial, action),
    }
}

fn send(app: &mut AppState, serial: Serial, action: Action) {
    let Some(form) = form_mut(app) else { return };
    if form.busy.is_some() {
        return;
    }
    let request = match action.request(form) {
        Ok(request) => request,
        Err(invalid) => {
            form.invalid = Some(invalid);
            return;
        }
    };
    form.failed = None;
    form.busy = Some(action.clone());
    app.daemon.clone().request(request, move |app, response| {
        update(app, Msg::Answered(serial, action, response.map(|_| ())));
    });
}

fn answered(app: &mut AppState, serial: Serial, action: &Action, outcome: Result<(), DaemonError>) {
    let showing = super::showing(app, serial, KEY);
    match outcome {
        Ok(()) if action.closes() => super::succeeded(app, serial, KEY, action.done()),
        Ok(()) => {
            update::update(app, update::Msg::Refresh);
            overlay::toast(app, Toast::success(action.done()));
            if let Some(form) = form_mut(app).filter(|_| showing) {
                form.busy = None;
                action.clear(form);
            }
            if showing && action.section() == Section::Links {
                load_links(app);
            }
        }
        Err(error) if showing => {
            if let Some(form) = form_mut(app) {
                form.busy = None;
                form.failed = Some((action.section(), error.to_string()));
            }
        }
        Err(error) => super::failed_unseen(app, copy::WHAT, &error),
    }
}
