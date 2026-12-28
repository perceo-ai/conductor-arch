//! The repository and workspace dialogs: add repository, new workspace,
//! workspace actions, new background task (WP-20), and a schedule.
//!
//! These are not a page. This module sits in the screen registry for what
//! the registry gives every screen: a state slot at `app.screens.dialogs`
//! that is reset when the machine changes, and daemon events. It claims no
//! route; the shell draws it above whichever screen is showing.
//!
//! Open one from anywhere with [`open`]:
//!
//! ```text
//! dialogs::open(app, Dialog::NewWorkspace { repository }, Some("new-workspace-button"));
//! ```
//!
//! One is open at a time, as in the Electron app: opening another replaces
//! it. Whether it is showing is `app.overlays.is_open(dialog.key())`.

mod add_repository;
mod agents;
mod background_task;
pub mod form;
mod new_workspace;
pub mod picker;
mod schedule;
mod workspace_actions;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use archductor_core::schedules::Schedule;
use rune::{Cx, El};

use crate::daemon::DaemonError;
use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::dialogs as copy;
use crate::ui::Ui;
use crate::ui::overlay::{self, Msg as Overlay};
use crate::ui::toast::Toast;
use crate::update;

pub use agents::{Agent, Agents, load as load_agents};
pub use form::Submit;

/// A dialog to open, with what it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    AddRepository,
    NewWorkspace { repository: String },
    WorkspaceActions { workspace: String },
    BackgroundTask { repository: String },
    /// Change `schedule`, or make a new one.
    Schedule { schedule: Option<Box<Schedule>> },
}

impl Dialog {
    /// The overlay key the dialog is drawn and found under.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::AddRepository => add_repository::KEY,
            Self::NewWorkspace { .. } => new_workspace::KEY,
            Self::WorkspaceActions { .. } => workspace_actions::KEY,
            Self::BackgroundTask { .. } => background_task::KEY,
            Self::Schedule { .. } => schedule::KEY,
        }
    }
}

/// The form behind the open dialog.
enum Form {
    AddRepository(Box<add_repository::Form>),
    NewWorkspace(Box<new_workspace::Form>),
    WorkspaceActions(Box<workspace_actions::Form>),
    BackgroundTask(Box<background_task::Form>),
    Schedule(Box<schedule::Form>),
}

impl Form {
    const fn key(&self) -> &'static str {
        match self {
            Self::AddRepository(_) => add_repository::KEY,
            Self::NewWorkspace(_) => new_workspace::KEY,
            Self::WorkspaceActions(_) => workspace_actions::KEY,
            Self::BackgroundTask(_) => background_task::KEY,
            Self::Schedule(_) => schedule::KEY,
        }
    }
}

/// Which opening of a dialog an answer belongs to. An answer for an earlier
/// opening must not land in the form that replaced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Serial(u64);

#[derive(Default)]
pub struct State {
    serial: u64,
    form: Option<Form>,
    /// The element focus returns to when the dialog closes.
    opener: Option<String>,
    /// The agents this machine offers, shared by the forms that pick one.
    pub agents: Agents,
}

impl State {
    /// What was typed into the open dialog's fields would be lost by
    /// replacing it. `false` when nothing is open.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.form.is_none()
    }

    fn serial(&self) -> Serial {
        Serial(self.serial)
    }

}

/// The key focus goes back to when the open dialog closes.
#[cfg(test)]
#[must_use]
pub fn opener(app: &AppState) -> Option<&str> {
    app.screens.dialogs.opener.as_deref()
}

/// Open `dialog`, replacing any other. `opener` is the key of the element
/// that asked, so focus goes back to it afterwards.
pub fn open(app: &mut AppState, dialog: Dialog, opener: Option<&str>) {
    close(app);
    let state = &mut app.screens.dialogs;
    state.serial += 1;
    state.opener = opener.map(str::to_owned);
    let key = dialog.key();
    // The form, and what to fetch for it once it is on screen.
    let (form, on_open): (Form, fn(&mut AppState)) = match dialog {
        Dialog::AddRepository => (Form::AddRepository(Box::default()), |_| {}),
        Dialog::NewWorkspace { repository } => (
            Form::NewWorkspace(Box::new(new_workspace::Form::new(&repository))),
            new_workspace::on_open,
        ),
        Dialog::WorkspaceActions { workspace } => (
            Form::WorkspaceActions(Box::new(workspace_actions::Form::new(&workspace))),
            workspace_actions::on_open,
        ),
        Dialog::BackgroundTask { repository } => (
            Form::BackgroundTask(Box::new(background_task::Form::new(&repository))),
            agents::load,
        ),
        Dialog::Schedule { schedule } => {
            let form = schedule::Form::new(schedule);
            (Form::Schedule(Box::new(form)), schedule::on_open)
        }
    };
    state.form = Some(form);
    overlay::update(app, Overlay::OpenDialog(key.to_owned()));
    on_open(app);
}

/// Which dialog is on show, and what about. For tests of the buttons and
/// commands that open one. Escape closes the overlay and leaves the form
/// behind until the next opening, so the overlay is what says it is open.
#[cfg(test)]
#[must_use]
pub fn on_show(app: &AppState) -> Option<Dialog> {
    let dialog = match app.screens.dialogs.form.as_ref()? {
        Form::AddRepository(_) => Dialog::AddRepository,
        Form::NewWorkspace(form) => Dialog::NewWorkspace {
            repository: form.repository.clone(),
        },
        Form::WorkspaceActions(form) => Dialog::WorkspaceActions {
            workspace: form.workspace.clone(),
        },
        Form::BackgroundTask(form) => Dialog::BackgroundTask {
            repository: form.repository.clone(),
        },
        Form::Schedule(form) => Dialog::Schedule {
            schedule: form.was.clone(),
        },
    };
    app.overlays.is_open(dialog.key()).then_some(dialog)
}

/// Close whichever of these dialogs is open and forget its form.
pub fn close(app: &mut AppState) {
    if let Some(form) = app.screens.dialogs.form.take() {
        overlay::update(app, Overlay::Close(form.key().to_owned()));
    }
}

/// Whether an answer for `serial` still has its dialog on screen.
fn showing(app: &AppState, serial: Serial, key: &str) -> bool {
    app.screens.dialogs.serial() == serial
        && app.screens.dialogs.form.is_some()
        && app.overlays.is_open(key)
}

/// A request finished well: read the inventory again, close the dialog if it
/// is still the one that asked, and say so.
fn succeeded(app: &mut AppState, serial: Serial, key: &str, said: &str) {
    update::update(app, update::Msg::Refresh);
    if app.screens.dialogs.serial() == serial && app.screens.dialogs.form.is_some() {
        close(app);
    } else {
        overlay::update(app, Overlay::Close(key.to_owned()));
    }
    overlay::toast(app, Toast::success(said));
}

/// A request failed after its dialog was closed, so there is no form left to
/// show the reason in. Say it in a toast instead of losing it.
fn failed_unseen(app: &mut AppState, what: &str, error: &DaemonError) {
    if matches!(error, DaemonError::Superseded) {
        return;
    }
    let reason = error.to_string();
    overlay::toast(
        app,
        Toast::error(&copy::failed_after_close(what, &reason)),
    );
}

/// Draw the open dialog into the overlay layer. Called by the shell after
/// the screen, on every route.
pub fn view(app: &AppState, ui: &mut Ui) {
    let state = &app.screens.dialogs;
    let opener = state.opener.as_deref();
    match &state.form {
        None => {}
        Some(Form::AddRepository(form)) => add_repository::view(app, form, opener, ui),
        Some(Form::NewWorkspace(form)) => new_workspace::view(app, form, opener, ui),
        Some(Form::WorkspaceActions(form)) => workspace_actions::view(app, form, opener, ui),
        Some(Form::BackgroundTask(form)) => background_task::view(app, form, opener, ui),
        Some(Form::Schedule(form)) => schedule::view(app, form, opener, ui),
    }
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    /// No route: dialogs show above every page.
    fn handles(_: &Route) -> bool {
        false
    }

    fn title(_: &AppState) -> String {
        String::new()
    }

    fn view(_: &AppState, _: &mut Cx<AppState>, _: &mut Ui) -> El {
        rune::el()
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        workspace_actions::on_daemon_event(app, event);
    }
}
