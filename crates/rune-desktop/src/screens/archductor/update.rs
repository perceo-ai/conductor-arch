//! Every change the Archductor screen makes: sending a message, and the two
//! dialogs. Renaming, pausing and deleting are the sidebar's, which already
//! asks first; the page sends the same messages.

use archductor_core::archcar::protocol::{ArchcarInputKind, ArchcarRequest};
use archductor_core::archductors::Archductor;
use archductor_core::session_kind::SessionKind;
use rune::TextEdit;

use super::forms;
use crate::daemon::{DaemonError, Transport};
use crate::state::{AppState, Route};
use crate::strings::archductor as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

pub enum Msg {
    /// The page for this Archductor is showing.
    Enter(i64),
    /// Send what is written to this Archductor.
    Send(i64),
    Sent {
        archductor: i64,
        text: String,
        result: Result<(), DaemonError>,
    },
    /// Open the new-Archductor dialog. `opener` gets focus back.
    OpenCreate { opener: Option<String> },
    /// Open the dialog that changes what this Archductor watches.
    OpenWatch {
        archductor: i64,
        opener: Option<String>,
    },
    Agent(String),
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
            app.screens.archductor.drafts.entry(archductor).or_default();
            crate::screens::dialogs::load_agents(app);
        }
        Msg::Send(archductor) => send_message(app, archductor),
        Msg::Sent {
            archductor,
            text,
            result,
        } => sent(app, archductor, text, result),
        Msg::OpenCreate { opener } => forms::open_create(app, opener),
        Msg::OpenWatch { archductor, opener } => forms::open_watch(app, archductor, opener),
        Msg::Agent(agent) => {
            if let Some(form) = &mut app.screens.archductor.create {
                form.agent = Some(agent);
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

fn send_message(app: &mut AppState, id: i64) {
    let Some(archductor) = app.inventory.archductor(id).cloned() else {
        return;
    };
    let Some(draft) = app.screens.archductor.drafts.get_mut(&id) else {
        return;
    };
    let text = draft.text.text.trim().to_owned();
    if text.is_empty() || draft.sending {
        return;
    }
    draft.text = TextEdit::new("");
    draft.sending = true;
    let message = text.clone();
    app.daemon.clone().run(
        move |transport| deliver(transport, &archductor, message),
        move |app, result| {
            update(
                app,
                Msg::Sent {
                    archductor: id,
                    text,
                    result,
                },
            );
        },
    );
}

/// Start the Archductor's agent if it is not running, then queue the
/// message. Its chat lives in a hidden workspace of its own, which is the
/// workspace every chat request is given.
fn deliver(transport: &dyn Transport, archductor: &Archductor, text: String) -> Result<(), DaemonError> {
    let kind = SessionKind::new(&archductor.provider);
    transport.send(ArchcarRequest::EnsureChatThreadSession {
        workspace: archductor.workspace.clone(),
        thread_id: archductor.thread_id,
        kind,
        harness: None,
    })?;
    transport.send(ArchcarRequest::QueueChatInput {
        thread_id: archductor.thread_id,
        input: text,
        visible_input: None,
        kind: ArchcarInputKind::User,
        session_kind: kind,
        verbatim: false,
    })?;
    Ok(())
}

fn sent(app: &mut AppState, id: i64, text: String, result: Result<(), DaemonError>) {
    let Some(draft) = app.screens.archductor.drafts.get_mut(&id) else {
        return;
    };
    draft.sending = false;
    match result {
        Ok(()) | Err(DaemonError::Superseded) => {}
        Err(error) => {
            // Nothing was sent, so what was written goes back in the box,
            // unless something newer is already there.
            if draft.text.text.is_empty() {
                draft.text = TextEdit::new(&text);
            }
            let reason = error.to_string();
            overlay::toast(app, Toast::error(copy::SEND_FAILED).detail(&reason));
        }
    }
}
