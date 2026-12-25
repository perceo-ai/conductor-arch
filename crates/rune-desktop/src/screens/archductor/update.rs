//! Every change the Archductor screen makes: the two dialogs. Messages are
//! the workspace composer's. Renaming, pausing and deleting are the sidebar's, which already
//! asks first; the page sends the same messages.

use archductor_core::archductors::Archductor;
use rune::TextEdit;

use super::{chat, forms};
use crate::daemon::DaemonError;
use crate::state::{AppState, Route};

pub enum Msg {
    /// The page for this Archductor is showing.
    Enter(i64),
    /// Open the new-Archductor dialog. `opener` gets focus back.
    OpenCreate { opener: Option<String> },
    /// Open the dialog that changes what this Archductor watches.
    OpenWatch {
        archductor: i64,
        opener: Option<String>,
    },
    /// An agent and one of its models, picked together.
    Pick {
        agent: String,
        model: Option<String>,
    },
    /// In the new-Archductor dialog: show the picker, use what it holds, or
    /// go back without it.
    Choose,
    UseChosen,
    Back,
    ToggleWorkspace(String),
    ToggleChat { workspace: String, thread_id: i64 },
    Create,
    Created(u64, Result<Archductor, DaemonError>),
    Save,
    Saved(u64, Result<Archductor, DaemonError>),
}

/// A handler that sends the message `make` builds.
pub fn send(make: impl Fn() -> Msg + 'static) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, make())
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Enter(archductor) => {
            crate::screens::dialogs::load_agents(app);
            chat::load(app, archductor);
        }
        Msg::OpenCreate { opener } => forms::open_create(app, opener),
        Msg::OpenWatch { archductor, opener } => forms::open_watch(app, archductor, opener),
        Msg::Pick { agent, model } => {
            if let Some(form) = &mut app.screens.archductor.create {
                form.agent = Some(agent);
                form.model = model;
            }
        }
        Msg::Choose => {
            if let Some(form) = &mut app.screens.archductor.create {
                form.choosing = Some(form.selection.clone());
                form.filter = TextEdit::new("");
            }
        }
        Msg::UseChosen => {
            if let Some(form) = &mut app.screens.archductor.create
                && let Some(chosen) = form.choosing.take()
            {
                form.selection = chosen;
            }
        }
        Msg::Back => {
            if let Some(form) = &mut app.screens.archductor.create {
                form.choosing = None;
            }
        }
        Msg::ToggleWorkspace(workspace) => {
            if let Some(selection) = forms::picking(app) {
                selection.toggle_workspace(&workspace);
            }
        }
        Msg::ToggleChat {
            workspace,
            thread_id,
        } => {
            if let Some(selection) = forms::picking(app) {
                selection.toggle_chat(&workspace, thread_id);
            }
        }
        Msg::Create => forms::create(app),
        Msg::Created(serial, result) => forms::created(app, serial, result),
        Msg::Save => forms::save(app),
        Msg::Saved(serial, result) => forms::saved(app, serial, result),
    }
}

/// Use the daemon's copy of an Archductor at once, ahead of the next read
/// of the list.
pub(super) fn keep(app: &mut AppState, archductor: Archductor) {
    let mut all = app.inventory.archductors().to_vec();
    match all.iter_mut().find(|held| held.id == archductor.id) {
        Some(held) => *held = archductor,
        None => all.push(archductor),
    }
    app.inventory.set_archductors(all);
}

/// The Archductor the page is showing, if the route is one.
#[must_use]
pub fn on_show(app: &AppState) -> Option<&Archductor> {
    match app.nav.current() {
        Route::Archductor { id } => app.inventory.archductor(*id),
        _ => None,
    }
}
