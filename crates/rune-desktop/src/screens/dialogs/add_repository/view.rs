//! How the add-repository dialog is drawn.

use rune::{El, TextEdit, Tx, col};

use super::{Folder, Form, Invalid, KEY, Msg, Source, browse, browse_blocked, form_mut, update};
use crate::screens::dialogs::form::{self, TextField};
use crate::screens::dialogs::picker::{self, Choice, Picker, Words};
use crate::state::AppState;
use crate::strings::dialogs::{self as shared, add_repository as copy};
use crate::theme::space;
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{self, Segments, Ui, icons};

fn send(msg: fn() -> Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg())
}

fn path_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.path)
}

fn name_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.name)
}

fn destination_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.destination)
}

fn filter_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.filter)
}

pub fn view(app: &AppState, form: &Form, opener: Option<&str>, ui: &mut Ui) {
    if !app.overlays.is_open(KEY) {
        return;
    }
    let tabs = Segments::new("add-repository-source", copy::SOURCE)
        .option(copy::LOCAL)
        .option(copy::CLONE)
        .selected(Source::ALL.iter().position(|source| *source == form.source).unwrap_or(0))
        .build(ui, |app, index| {
            if let Some(source) = Source::ALL.get(index) {
                update(app, Msg::Show(*source));
            }
        });
    let blocked = browse_blocked(app);
    let fields = match form.source {
        Source::Local => local(form, blocked.as_deref(), ui),
        Source::Clone => clone(app, form, blocked.as_deref(), ui),
    };
    let name = TextField::new("add-repository-name", copy::NAME, &form.name)
        .placeholder(copy::NAME_PLACEHOLDER)
        .help(copy::NAME_HELP)
        .build(ui, name_lens, send(|| Msg::Submit));
    let body = col()
        .w_full()
        .gap(space::LG)
        .child(tabs)
        .children(fields)
        .child(name);
    let body = match form.submit.error() {
        Some(reason) => body.child(form::failure(ui, "add-repository-failure", reason)),
        None => body,
    };
    let submit_name = match form.source {
        Source::Local => copy::ADD,
        Source::Clone => copy::CLONE_AND_ADD,
    };
    let dialog = Dialog::new(KEY, copy::TITLE)
        .description(copy::DETAIL)
        .width(DialogWidth::Wide)
        .scrollable()
        .child(body)
        .action(form::cancel(ui, KEY))
        .action(form::primary(
            ui,
            KEY,
            submit_name,
            shared::WORKING,
            &form.submit,
            send(|| Msg::Submit),
        ));
    match opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}

/// The folder button inside a path field. Off, with the reason as its
/// tooltip, when the folder is on another machine.
fn browse_button(ui: &Ui, key: &str, folder: Folder, blocked: Option<&str>) -> El {
    let button = ui::icon_button(&icons::FOLDER, shared::BROWSE).disabled(blocked.is_some());
    match blocked {
        Some(reason) => button.help(reason),
        None => button.on_press(move |app: &mut AppState, tx: &mut Tx| browse(app, tx, folder)),
    }
    .build(&ui.kit)
    .key(key)
}

fn local(form: &Form, blocked: Option<&str>, ui: &Ui) -> Vec<El> {
    let error = (form.invalid == Some(Invalid::Path)).then_some(copy::PATH_NEEDED);
    let path = TextField::new("add-repository-path", copy::PATH, &form.path)
        .placeholder(copy::PATH_PLACEHOLDER)
        .error(error)
        .autofocus()
        .trailing(browse_button(ui, "add-repository-browse", Folder::Repository, blocked));
    let path = match blocked {
        Some(reason) => path.help(reason),
        None => path,
    }
    .build(ui, path_lens, send(|| Msg::Submit));
    vec![path]
}

fn clone(app: &AppState, form: &Form, blocked: Option<&str>, ui: &Ui) -> Vec<El> {
    // The list comes from this computer's GitHub sign-in, and the clone
    // happens where the background service runs. They must be one place.
    if app.daemon.is_remote() {
        let reason = copy::clone_needs_this_computer(&app.daemon.label());
        return vec![form::note(ui, "add-repository-clone-blocked", &reason)];
    }
    let typed = form.filter.text.trim();
    let all = form.repositories.items();
    let choices = all
        .iter()
        .filter(|repository| picker::matches(typed, &repository.full_name))
        .map(|repository| Choice {
            id: repository.full_name.clone(),
            title: repository.full_name.clone(),
            detail: repository.owner.clone(),
            changed_at: repository.pushed_at.clone(),
            initials: Some(picker::initials(&repository.owner)),
        })
        .collect();
    let failure = match &form.repositories {
        picker::Fetch::Failed(reason) => Some(reason.as_str()),
        _ => None,
    };
    let repositories = Picker {
        key: "add-repository-picker",
        words: Words {
            heading: copy::REPOSITORY,
            search_label: copy::SEARCH,
            search_placeholder: copy::SEARCH_PLACEHOLDER,
            loading: copy::LOADING,
            none: copy::NONE,
            no_match: copy::NO_MATCH,
        },
        filter: &form.filter,
        total: all.len(),
        choices,
        selected: form.selected.as_deref(),
        loading: form.repositories.is_loading(),
        failure,
        error: (form.invalid == Some(Invalid::Repository)).then_some(copy::REPOSITORY_NEEDED),
    }
    .build(
        ui,
        filter_lens,
        |app, id| update(app, Msg::Select(id.map(str::to_owned))),
        send(|| Msg::Reload),
    );
    let lands = form.clone_destination().map(|path| copy::clones_into(&path));
    let error = (form.invalid == Some(Invalid::Destination)).then_some(copy::DESTINATION_NEEDED);
    let destination =
        TextField::new("add-repository-destination", copy::DESTINATION, &form.destination)
            .placeholder(copy::DESTINATION_PLACEHOLDER)
            .error(error)
            .trailing(browse_button(
                ui,
                "add-repository-browse-destination",
                Folder::Destination,
                blocked,
            ));
    let destination = match &lands {
        Some(lands) => destination.help(lands),
        None => destination,
    }
    .build(ui, destination_lens, send(|| Msg::Submit));
    vec![repositories, destination]
}
