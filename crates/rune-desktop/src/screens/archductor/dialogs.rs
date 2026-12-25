//! How the two dialogs are drawn: new Archductor, and what one watches.
//! The shell draws them above whichever screen is showing, because both
//! open from the sidebar as well as from the page.

use rune::{El, TextEdit, col, icon, row};
use rune_kit::{Button, ButtonVariant, Field, TextArea};

use super::chips::Chip;
use super::forms::{CREATE_KEY, WATCH_KEY, agent};
use super::picker;
use super::state::{CreateForm, WatchForm};
use super::update::{Msg, send};
use crate::screens::dialogs::form;
use crate::screens::dialogs::picker::Fetch;
use crate::state::AppState;
use crate::strings::archductor as copy;
use crate::strings::dialogs as shared;
use crate::theme::{size, space};
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{Segments, Ui, empty_state, icons};

/// The fewest and the most lines the instructions box shows.
const INSTRUCTION_ROWS: (usize, usize) = (3, 8);

pub fn view(app: &AppState, ui: &mut Ui) {
    let state = &app.screens.archductor;
    if let Some(form) = &state.create {
        create(app, form, ui);
    }
    if let Some(form) = &state.watch {
        watch(app, form, ui);
    }
}

fn create_form(app: &mut AppState) -> Option<&mut CreateForm> {
    app.screens.archductor.create.as_mut()
}

fn create(app: &AppState, form: &CreateForm, ui: &mut Ui) {
    if !app.overlays.is_open(CREATE_KEY) {
        return;
    }
    let dialog = Dialog::new(CREATE_KEY, copy::NEW_TITLE)
        .width(DialogWidth::Wide)
        .scrollable();
    let dialog = match &form.choosing {
        // The picker takes the dialog's place until it is used or dropped.
        Some(choosing) => dialog
            .description(copy::WATCH_HELP)
            .child(picker::view(app, ui, "archductor-pick", choosing, &form.filter, |app| {
                create_form(app).map(|form| &mut form.filter)
            }))
            .action(form::action(ui, "archductor-pick-back", copy::BACK, false, send(|| Msg::Back)))
            .action(
                Button::new(copy::USE_THESE)
                    .variant(ButtonVariant::Contrast)
                    .on_press(send(|| Msg::UseChosen))
                    .build(&ui.kit)
                    .key("archductor-pick-use"),
            ),
        None => dialog
            .description(copy::NEW_DETAIL)
            .child(create_body(app, form, ui))
            .action(form::cancel(ui, CREATE_KEY))
            .action(form::primary(
                ui,
                CREATE_KEY,
                copy::CREATE,
                copy::CREATING,
                &form.submit,
                send(|| Msg::Create),
            )),
    };
    match &form.opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}

fn create_body(app: &AppState, form: &CreateForm, ui: &Ui) -> El {
    let name = form::TextField::new("archductor-name", copy::NAME, &form.name)
        .placeholder(copy::NAME_PLACEHOLDER)
        .error(form.name_needed.then_some(copy::NAME_NEEDED))
        .autofocus()
        .build(ui, |app| create_form(app).map(|form| &mut form.name), send(|| Msg::Create));
    let instructions = TextArea::new(&form.instructions)
        .label(copy::INSTRUCTIONS)
        .placeholder(copy::INSTRUCTIONS_PLACEHOLDER)
        .width(None)
        .auto_grow(INSTRUCTION_ROWS.0, INSTRUCTION_ROWS.1)
        .on_edit_opt(|app: &mut AppState| -> Option<&mut TextEdit> {
            create_form(app).map(|form| &mut form.instructions)
        })
        .build(&ui.kit)
        .key("archductor-instructions");
    let instructions = Field::new()
        .label(copy::INSTRUCTIONS)
        .control(instructions)
        .suffix(copy::INSTRUCTIONS_HELP)
        .build(&ui.kit);
    let body = col()
        .w_full()
        .gap(space::LG)
        .child(name)
        .child(agents(app, form, ui))
        .child(instructions)
        .child(watched(app, form, ui));
    match form.submit.error() {
        Some(reason) => body.child(form::failure(ui, "archductor-create-failure", reason)),
        None => body,
    }
}

/// One segment per agent that can work unattended, as the machine lists
/// them. With no list the daemon picks, so the form can still be sent.
fn agents(app: &AppState, form: &CreateForm, ui: &Ui) -> El {
    let list = &app.screens.dialogs.agents;
    let note = match &list.fetch {
        Fetch::Idle | Fetch::Loading => Some(shared::LOADING_AGENTS),
        Fetch::Failed(reason) => Some(reason.as_str()),
        Fetch::Ready(_) if list.managed().next().is_none() => Some(shared::NO_AGENTS),
        Fetch::Ready(_) => None,
    };
    if let Some(note) = note {
        return form::note(ui, "archductor-agents", note);
    }
    let current = agent(app, form);
    let keys: Vec<String> = list.managed().map(|agent| agent.key.clone()).collect();
    let segments = list
        .managed()
        .fold(Segments::new("archductor-agent", shared::AGENT).fit(), |segments, agent| {
            segments.option(&agent.name)
        });
    let segments = match keys.iter().position(|key| Some(key) == current.as_ref()) {
        Some(index) => segments.selected(index),
        None => segments,
    };
    let control = segments.build(ui, move |app, index| {
        if let Some(key) = keys.get(index) {
            super::update::update(app, Msg::Agent(key.clone()));
        }
    });
    Field::new().label(shared::AGENT).control(control).build(&ui.kit)
}

/// What is picked so far, and the way into the picker.
fn watched(app: &AppState, form: &CreateForm, ui: &Ui) -> El {
    let chips = Chip::picked(&form.selection, &app.screens.archductor.catalog);
    let choose = Button::new(copy::CHOOSE_SHORT)
        .variant(ButtonVariant::Neutral)
        .leading_with(|color| icon(&icons::PLUS, size::ICON_SM).color(color))
        .on_press(send(|| Msg::Choose))
        .build(&ui.kit)
        .key("archductor-create-choose");
    let strip = row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(space::MD)
        .role("list")
        .label(copy::WATCH)
        .children(chips.iter().map(|chip| chip.build(ui)))
        .child(choose);
    form::section(ui, "archductor-create-watch", copy::WATCH, Some(copy::WATCH_HELP), vec![strip])
}

fn watch(app: &AppState, form: &WatchForm, ui: &mut Ui) {
    if !app.overlays.is_open(WATCH_KEY) {
        return;
    }
    let Some(archductor) = app.inventory.archductor(form.archductor) else {
        // Deleted while the dialog was open.
        Dialog::new(WATCH_KEY, copy::GONE_TITLE)
            .child(empty_state(ui, &icons::RADAR, copy::GONE_TITLE, copy::GONE_DETAIL))
            .action(form::cancel(ui, WATCH_KEY))
            .build(app, ui);
        return;
    };
    let body = col().w_full().gap(space::LG).child(picker::view(
        app,
        ui,
        "archductor-pick",
        &form.selection,
        &form.filter,
        |app| app.screens.archductor.watch.as_mut().map(|form| &mut form.filter),
    ));
    let body = match form.submit.error() {
        Some(reason) => body.child(form::failure(ui, "archductor-watch-failure", reason)),
        None => body,
    };
    let dialog = Dialog::new(WATCH_KEY, &copy::watch_title(&archductor.name))
        .width(DialogWidth::Wide)
        .scrollable()
        .child(body)
        .action(form::cancel(ui, WATCH_KEY))
        .action(form::primary(
            ui,
            WATCH_KEY,
            copy::SAVE,
            copy::SAVING,
            &form.submit,
            send(|| Msg::Save),
        ));
    match &form.opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}
