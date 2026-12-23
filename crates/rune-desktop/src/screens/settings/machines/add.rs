//! The add-machine dialog: an address, a token when the address needs one,
//! a name, and the machines found on the person's Tailscale network.

use rune::{El, TextEdit, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Callout, Field, Spinner, TextInput};

use super::ADD_DIALOG;
use super::state::{Adding, Form};
use super::update::{Msg, send, update};
use crate::daemon::{MachineAddress, Nearby};
use crate::state::AppState;
use crate::strings::{dialog, machines as copy};
use crate::theme::{radius, size, space, typography};
use crate::ui::dialog::Dialog;
use crate::ui::overlay;
use crate::ui::{StatusTone, Ui, label, status_pill};

fn submit(app: &mut AppState, _: &mut Tx) {
    update(app, Msg::Add);
}

pub fn dialog(app: &AppState, ui: &mut Ui) {
    if !app.overlays.is_open(ADD_DIALOG) {
        return;
    }
    let form = &app.screens.settings.machines.form;
    let connecting = form.adding == Adding::Connecting;
    let address = TextInput::new(&form.address)
        .label(copy::ADDRESS)
        .placeholder(copy::ADDRESS_PLACEHOLDER)
        .width(None)
        .autofocus()
        .on_edit(|app: &mut AppState| -> &mut TextEdit { &mut app.screens.settings.machines.form.address })
        .on_submit(submit)
        .build(&ui.kit)
        .key("add-machine-address");
    let name = TextInput::new(&form.name)
        .label(copy::NAME)
        .placeholder(copy::NAME_PLACEHOLDER)
        .width(None)
        .on_edit(|app: &mut AppState| -> &mut TextEdit { &mut app.screens.settings.machines.form.name })
        .on_submit(submit)
        .build(&ui.kit)
        .key("add-machine-name");
    let fields = col()
        .w_full()
        .gap(space::LG)
        .child(Field::new().label(copy::ADDRESS).control(address).build(&ui.kit));
    // An SSH address is its own credential: there is no token to ask for.
    let fields = if MachineAddress::is_ssh(&form.address.text) {
        fields
    } else {
        let token = TextInput::new(&form.token)
            .label(copy::TOKEN)
            .placeholder(copy::TOKEN_PLACEHOLDER)
            .width(None)
            .secure()
            .on_edit(|app: &mut AppState| -> &mut TextEdit { &mut app.screens.settings.machines.form.token })
            .on_submit(submit)
            .build(&ui.kit)
            .key("add-machine-token");
        fields.child(Field::new().label(copy::TOKEN).control(token).build(&ui.kit))
    };
    let fields = fields.child(Field::new().label(copy::NAME).control(name).build(&ui.kit));
    let fields = match &form.adding {
        Adding::Failed(reason) => fields.child(
            Callout::danger()
                .description(reason.clone())
                .role("alert")
                .build(&ui.kit)
                .key("add-machine-error"),
        ),
        Adding::Idle | Adding::Connecting => fields,
    };
    let cancel = Button::new(dialog::CANCEL)
        .variant(ButtonVariant::Ghost)
        .on_press(overlay::close(ADD_DIALOG))
        .build(&ui.kit)
        .key("add-machine-cancel");
    let confirm = Button::new(if connecting { copy::ADDING } else { copy::ADD_CONFIRM })
        .variant(if connecting {
            ButtonVariant::Loading
        } else {
            ButtonVariant::Contrast
        })
        .disabled(connecting || form.address.text.trim().is_empty())
        .on_press(send(Msg::Add))
        .build(&ui.kit)
        .key("add-machine-confirm");
    let built = Dialog::new(ADD_DIALOG, copy::ADD_TITLE)
        .description(copy::ADD_DETAIL)
        .opener("machines-add")
        .child(fields);
    let built = match nearby(form, ui) {
        Some(found) => built.child(found),
        None => built,
    };
    built.action(cancel).action(confirm).build(app, ui);
}

/// The machines found on the person's Tailscale network, or the line that
/// says the search is still running. Nothing when there are none.
fn nearby(form: &Form, ui: &Ui) -> Option<El> {
    let theme = &ui.theme;
    if form.looking {
        return Some(
            row()
                .items_center()
                .gap(space::MD)
                .child(Spinner::new().size(size::ICON).build(&ui.kit))
                .child(label(copy::NEARBY_LOOKING, typography::SMALL, theme.text.label))
                .role("status")
                .key("add-machine-looking"),
        );
    }
    if form.nearby.is_empty() {
        return None;
    }
    let rows = form
        .nearby
        .iter()
        .enumerate()
        .fold(col().w_full(), |rows, (index, found)| {
            rows.child(nearby_row(ui, index, found))
        })
        .radius(radius::MD)
        .border(size::BORDER, theme.border.hairline.into());
    Some(
        col()
            .w_full()
            .gap(space::MD)
            .child(label(copy::NEARBY, typography::OVERLINE, theme.text.faint).role("heading"))
            .child(rows)
            .key("add-machine-nearby"),
    )
}

fn nearby_row(ui: &Ui, index: usize, found: &Nearby) -> El {
    let theme = &ui.theme;
    let hint = if found.needs_token {
        copy::NEEDS_TOKEN
    } else {
        copy::NO_TOKEN_NEEDED
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(space::HAIR)
        .child(label(&found.name, typography::BODY_STRONG, theme.text.heading).truncate())
        .child(label(&found.address, typography::CODE_SMALL, theme.text.label).truncate())
        .child(label(hint, typography::CAPTION, theme.text.faint));
    let trailing = if found.saved {
        status_pill(ui, StatusTone::Neutral, copy::SAVED)
    } else {
        Button::new(copy::USE)
            .variant(ButtonVariant::Neutral)
            .help(copy::use_label(&found.name))
            .on_press(send(Msg::UseNearby(index)))
            .build(&ui.kit)
            .key(format!("add-machine-use-{index}"))
    };
    row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .px(space::LG)
        .py(space::MD)
        .child(words)
        .child(trailing)
        .key(format!("add-machine-nearby-{index}"))
}
