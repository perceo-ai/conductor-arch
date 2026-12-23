//! The two dialogs' forms: opening them, and sending what they hold.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archductors::Archductor;
use rune::TextEdit;

use super::selection::Selection;
use super::state::{CreateForm, WatchForm};
use super::update::{Msg, keep, update};
use super::catalog;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::screens::dialogs::{self, Submit};
use crate::state::{AppState, Route};
use crate::strings::archductor as copy;
use crate::strings::dialogs::failed_after_close;
use crate::ui::overlay::{self, Msg as Overlay};
use crate::ui::toast::Toast;
use crate::update as shell;

pub const CREATE_KEY: &str = "archductor-create";
pub const WATCH_KEY: &str = "archductor-watch";

pub fn open_create(app: &mut AppState, opener: Option<String>) {
    // One of the two at a time: they share the picker.
    overlay::update(app, Overlay::Close(WATCH_KEY.to_owned()));
    let serial = app.screens.archductor.next_serial();
    app.screens.archductor.create = Some(CreateForm {
        name: TextEdit::new(""),
        agent: None,
        instructions: TextEdit::new(""),
        selection: Selection::default(),
        choosing: None,
        filter: TextEdit::new(""),
        name_needed: false,
        submit: Submit::Idle,
        opener,
        serial,
    });
    overlay::update(app, Overlay::OpenDialog(CREATE_KEY.to_owned()));
    dialogs::load_agents(app);
    catalog::load(app);
}

pub fn open_watch(app: &mut AppState, archductor: i64, opener: Option<String>) {
    overlay::update(app, Overlay::Close(CREATE_KEY.to_owned()));
    let selection = app
        .inventory
        .archductor(archductor)
        .map(|facts| Selection::from_targets(&facts.targets))
        .unwrap_or_default();
    let serial = app.screens.archductor.next_serial();
    app.screens.archductor.watch = Some(WatchForm {
        archductor,
        selection,
        filter: TextEdit::new(""),
        submit: Submit::Idle,
        opener,
        serial,
    });
    overlay::update(app, Overlay::OpenDialog(WATCH_KEY.to_owned()));
    catalog::load(app);
}

/// The selection the picker on screen is changing, if one is.
pub fn picking(app: &mut AppState) -> Option<&mut Selection> {
    let state = &mut app.screens.archductor;
    if app.overlays.is_open(WATCH_KEY) {
        state.watch.as_mut().map(|form| &mut form.selection)
    } else if app.overlays.is_open(CREATE_KEY) {
        state.create.as_mut().and_then(|form| form.choosing.as_mut())
    } else {
        None
    }
}

/// The agent a new Archductor runs on: the one picked, else the one this
/// device's new chats use, else the first that can work unattended. `None`
/// leaves the choice to the daemon.
#[must_use]
pub fn agent(app: &AppState, form: &CreateForm) -> Option<String> {
    let agents = &app.screens.dialogs.agents;
    let remembered = app.prefs.chat.default_model.as_ref();
    match form.agent.as_deref() {
        Some(picked) => agents.managed().find(|agent| agent.key == picked),
        None => agents.preferred(remembered.map(|choice| choice.agent.as_str())),
    }
    .map(|agent| agent.key.clone())
}

pub fn create(app: &mut AppState) {
    let provider = match &app.screens.archductor.create {
        Some(form) => agent(app, form),
        None => return,
    };
    let Some(form) = &mut app.screens.archductor.create else {
        return;
    };
    if form.submit.is_busy() {
        return;
    }
    let name = form.name.text.trim().to_owned();
    form.name_needed = name.is_empty();
    if form.name_needed {
        return;
    }
    let message = form.instructions.text.trim();
    let request = ArchcarRequest::CreateArchductor {
        name,
        provider,
        targets: form.selection.specs(),
        message: (!message.is_empty()).then(|| message.to_owned()),
    };
    form.submit = Submit::Busy;
    let serial = form.serial;
    app.daemon.clone().request(request, move |app, response| {
        update(app, Msg::Created(serial, archductor(response)));
    });
}

fn archductor(response: Result<ArchcarResponse, DaemonError>) -> Result<Archductor, DaemonError> {
    response.and_then(|response| {
        expect_response!(response, ArchcarResponse::Archductor { archductor } => archductor)
    })
}

/// Whether the new-Archductor dialog opened as `serial` is still on screen.
fn creating(app: &AppState, serial: u64) -> bool {
    app.overlays.is_open(CREATE_KEY)
        && app
            .screens
            .archductor
            .create
            .as_ref()
            .is_some_and(|form| form.serial == serial)
}

fn watching(app: &AppState, serial: u64) -> bool {
    app.overlays.is_open(WATCH_KEY)
        && app
            .screens
            .archductor
            .watch
            .as_ref()
            .is_some_and(|form| form.serial == serial)
}

pub fn created(app: &mut AppState, serial: u64, result: Result<Archductor, DaemonError>) {
    let showing = creating(app, serial);
    match result {
        Ok(archductor) => {
            let id = archductor.id;
            keep(app, archductor);
            // The person is still here, so take them to what they made. If
            // they closed the dialog and moved on, leave them where they are.
            if showing {
                app.screens.archductor.create = None;
                overlay::update(app, Overlay::Close(CREATE_KEY.to_owned()));
                shell::update(app, shell::Msg::Navigate(Route::Archductor { id }));
            }
            shell::update(app, shell::Msg::Refresh);
        }
        Err(DaemonError::Superseded) => {}
        Err(error) if showing => {
            if let Some(form) = &mut app.screens.archductor.create {
                form.submit = Submit::Failed(error.to_string());
            }
        }
        Err(error) => unseen(app, copy::CREATE_WHAT, &error),
    }
}

pub fn save(app: &mut AppState) {
    let Some(form) = &mut app.screens.archductor.watch else {
        return;
    };
    if form.submit.is_busy() {
        return;
    }
    form.submit = Submit::Busy;
    let serial = form.serial;
    let request = ArchcarRequest::SetArchductorTargets {
        id: form.archductor,
        targets: form.selection.specs(),
    };
    app.daemon.clone().request(request, move |app, response| {
        update(app, Msg::Saved(serial, archductor(response)));
    });
}

pub fn saved(app: &mut AppState, serial: u64, result: Result<Archductor, DaemonError>) {
    let showing = watching(app, serial);
    match result {
        Ok(archductor) => {
            keep(app, archductor);
            if showing {
                app.screens.archductor.watch = None;
                overlay::update(app, Overlay::Close(WATCH_KEY.to_owned()));
            }
            shell::update(app, shell::Msg::Refresh);
        }
        Err(DaemonError::Superseded) => {}
        Err(error) if showing => {
            if let Some(form) = &mut app.screens.archductor.watch {
                form.submit = Submit::Failed(error.to_string());
            }
        }
        Err(error) => unseen(app, copy::SAVE_WHAT, &error),
    }
}

/// A request failed after its dialog was closed, so there is no form left to
/// show the reason in.
fn unseen(app: &mut AppState, what: &str, error: &DaemonError) {
    let reason = error.to_string();
    overlay::toast(app, Toast::error(&failed_after_close(what, &reason)));
}
