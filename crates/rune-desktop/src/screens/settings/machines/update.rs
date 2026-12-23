//! Every change to the saved machines: read, add, forget, switch.

use rune::TextEdit;

use super::state::{Adding, Form};
use super::{ADD_DIALOG, state_mut};
use crate::daemon::machines::Machines;
use crate::daemon::{DaemonError, DaemonId, MachineAddress, Nearby, NewMachine};
use crate::screens::settings;
use crate::state::{AppState, Load, Route};
use crate::strings::{connection, machines as copy};
use crate::ui::overlay::{self, Msg as Overlay};
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::update as shell;

/// Something the person did to the saved machines.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Read the saved machines again.
    Load,
    /// Open the add-machine dialog, empty.
    OpenAdd,
    /// Fill the form from a machine found nearby.
    UseNearby(usize),
    /// Open the add-machine dialog filled in for a machine found nearby,
    /// and connect at once when it needs no access token. The sidebar's
    /// switcher sends this.
    Connect(Nearby),
    /// Connect to what the form says, save it and switch to it.
    Add,
    Switch(DaemonId),
    /// Ask for a saved machine's new name.
    AskRename(String),
    /// Ask before forgetting a saved machine.
    AskForget(String),
}

/// A press handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg.clone())
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Load => load(app),
        Msg::OpenAdd => open_add(app),
        Msg::UseNearby(index) => use_nearby(app, index),
        Msg::Connect(found) => connect(app, &found),
        Msg::Add => add(app),
        Msg::Switch(daemon) => switch(app, daemon),
        Msg::AskRename(id) => ask_rename(app, &id),
        Msg::AskForget(id) => ask_forget(app, &id),
    }
}

fn load(app: &mut AppState) {
    app.daemon.clone().run(
        |transport| transport.directory().machines(),
        show,
    );
}

fn show(app: &mut AppState, outcome: Result<Machines, DaemonError>) {
    let state = state_mut(app);
    match outcome {
        Ok(machines) => {
            state.machines = Some(machines);
            state.load = Load::Ready;
        }
        // The app is on another machine now, and has read the list again.
        Err(DaemonError::Superseded) => {}
        Err(error) => state.load = Load::Failed(error.to_string()),
    }
}

/// Ask `daemon` to become the selection. Nothing changes until it answers.
fn switch(app: &mut AppState, daemon: DaemonId) {
    app.daemon.clone().run(
        move |transport| {
            transport.select(&daemon)?;
            Ok((daemon, transport.label()))
        },
        |app, outcome| match outcome {
            Ok((daemon, label)) => changed(app, daemon, label),
            // The switch already happened and was noticed first.
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let reason = connection::switch_failed(&error.to_string());
                overlay::toast(app, Toast::error(&reason));
            }
        },
    );
}

/// The selection moved. Everything on show belonged to the old machine and
/// the shell starts over; someone who was looking at settings stays there.
fn changed(app: &mut AppState, daemon: DaemonId, label: String) {
    let in_settings = matches!(app.nav.current(), Route::Settings);
    // Starting over forgets which section was open; it is put back, so the
    // row that was just pressed is still on screen saying "In use".
    let section = app.screens.settings.section;
    shell::update(app, shell::Msg::MachineChanged { daemon, label });
    if in_settings {
        shell::update(app, shell::Msg::Navigate(Route::Settings));
        settings::update(app, settings::Msg::Show(section));
    }
}

fn open_add(app: &mut AppState) {
    let state = state_mut(app);
    state.form = Form {
        looking: true,
        ..Form::default()
    };
    overlay::update(app, Overlay::OpenDialog(ADD_DIALOG.to_owned()));
    app.daemon.clone().run(
        |transport| transport.directory().nearby(),
        |app, outcome: Result<Vec<Nearby>, DaemonError>| {
            let form = &mut state_mut(app).form;
            form.looking = false;
            // Nothing found is not worth a message: the form still works.
            form.nearby = outcome.unwrap_or_default();
        },
    );
}

fn use_nearby(app: &mut AppState, index: usize) {
    let form = &mut state_mut(app).form;
    let Some(found) = form.nearby.get(index) else {
        return;
    };
    form.address = TextEdit::new(&found.address);
    form.name = TextEdit::new(&found.name);
    form.adding = Adding::Idle;
}

fn connect(app: &mut AppState, found: &Nearby) {
    open_add(app);
    let form = &mut state_mut(app).form;
    form.address = TextEdit::new(&found.address);
    form.name = TextEdit::new(&found.name);
    if !found.needs_token {
        add(app);
    }
}

fn add(app: &mut AppState) {
    let form = &mut state_mut(app).form;
    if form.adding == Adding::Connecting {
        return;
    }
    let address = match MachineAddress::parse(&form.address.text) {
        Ok(address) => address,
        Err(error) => {
            form.adding = Adding::Failed(copy::bad_address(&error));
            return;
        }
    };
    let machine = NewMachine {
        name: form.name.text.trim().to_owned(),
        token: if address.needs_token() {
            form.token.text.trim().to_owned()
        } else {
            String::new()
        },
        address,
    };
    form.adding = Adding::Connecting;
    app.daemon.clone().run(
        move |transport| {
            let id = transport.directory().add(&machine)?;
            let daemon = DaemonId::Saved(id);
            transport.select(&daemon)?;
            Ok((daemon, transport.label()))
        },
        added,
    );
}

fn added(app: &mut AppState, outcome: Result<(DaemonId, String), DaemonError>) {
    match outcome {
        Ok((daemon, label)) => {
            overlay::update(app, Overlay::Close(ADD_DIALOG.to_owned()));
            overlay::toast(app, Toast::success(&copy::added(&label)));
            changed(app, daemon, label);
        }
        // The switch already happened and was noticed first.
        Err(DaemonError::Superseded) => {
            overlay::update(app, Overlay::Close(ADD_DIALOG.to_owned()));
        }
        Err(error) => {
            state_mut(app).form.adding = Adding::Failed(sentence(&error.to_string()));
            // It may have been saved before the switch failed.
            load(app);
        }
    }
}

/// End a message with a full stop unless it already ends a sentence.
fn sentence(text: &str) -> String {
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

fn ask_rename(app: &mut AppState, id: &str) {
    let Some(machines) = &state_mut(app).machines else {
        return;
    };
    let Some(machine) = machines.saved.iter().find(|machine| machine.id == id) else {
        return;
    };
    let id = id.to_owned();
    let opener = super::view::rename_key(&id);
    let prompt = Prompt::input(
        &copy::rename_title(&machine.label),
        copy::RENAME_FIELD,
        &machine.label,
        copy::RENAME,
        move |app, name| rename(app, &id, name),
    )
    .opener(&opener);
    overlay::ask(app, prompt);
}

/// Save the new name. The machine, its address and what is in use stay as
/// they are; only what it is called changes.
fn rename(app: &mut AppState, id: &str, name: String) {
    let id = id.to_owned();
    app.daemon.clone().run(
        move |transport| {
            let directory = transport.directory();
            directory.rename(&id, &name)?;
            Ok((directory.machines()?, transport.label(), name))
        },
        |app, outcome| match outcome {
            Ok((machines, label, name)) => {
                overlay::toast(app, Toast::success(&copy::renamed(&name)));
                let daemon = machines.selected.clone();
                show(app, Ok(machines));
                // Not a switch: the same machine, under the name the rest
                // of the app now shows for it.
                shell::update(app, shell::Msg::MachineChanged { daemon, label });
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => overlay::toast(app, Toast::error(&sentence(&error.to_string()))),
        },
    );
}

fn ask_forget(app: &mut AppState, id: &str) {
    let state = state_mut(app);
    let Some(machines) = &state.machines else {
        return;
    };
    let Some(machine) = machines.saved.iter().find(|machine| machine.id == id) else {
        return;
    };
    let in_use = machines.selected == DaemonId::Saved(id.to_owned());
    let (id, name) = (id.to_owned(), machine.label.clone());
    let opener = super::view::forget_key(&id);
    let prompt = Prompt::confirm(
        &copy::forget_title(&name),
        if in_use {
            copy::FORGET_ACTIVE_DETAIL
        } else {
            copy::FORGET_DETAIL
        },
        copy::FORGET_CONFIRM,
        move |app| forget(app, &id, &name),
    )
    .destructive()
    .opener(&opener);
    overlay::ask(app, prompt);
}

fn forget(app: &mut AppState, id: &str, name: &str) {
    state_mut(app).forgetting = Some(id.to_owned());
    let (id, name) = (id.to_owned(), name.to_owned());
    app.daemon.clone().run(
        move |transport| {
            let directory = transport.directory();
            directory.forget(&id)?;
            // Forgetting the machine in use selects this computer.
            Ok((directory.machines()?, transport.label()))
        },
        move |app, outcome| {
            state_mut(app).forgetting = None;
            match outcome {
                Ok((machines, label)) => {
                    overlay::toast(app, Toast::success(&copy::forgot(&name)));
                    let daemon = machines.selected.clone();
                    show(app, Ok(machines));
                    changed(app, daemon, label);
                }
                Err(DaemonError::Superseded) => {}
                Err(error) => overlay::toast(app, Toast::error(&sentence(&error.to_string()))),
            }
        },
    );
}
