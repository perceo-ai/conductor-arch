//! The Machines section: this computer, the saved machines, which one is in
//! use, and the buttons to switch, forget and add.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Callout, Spinner};

use super::update::{Msg, send};
use crate::daemon::DaemonId;
use crate::daemon::machines::Machines;
use crate::state::{AppState, Load};
use crate::strings::{connection, machines as copy};
use crate::theme::{radius, size, space, typography};
use crate::ui::{StatusTone, Ui, label, status_pill};

/// The key of the Forget button for a saved machine.
pub(super) fn forget_key(id: &str) -> String {
    format!("machine-forget-{id}")
}

/// The key of the Rename button for a saved machine.
pub(super) fn rename_key(id: &str) -> String {
    format!("machine-rename-{id}")
}

pub fn section(app: &AppState, ui: &Ui) -> El {
    let theme = &ui.theme;
    let state = &app.screens.settings.machines;
    let pinned = state.pinned_to();
    let add = Button::new(copy::ADD)
        .variant(ButtonVariant::Neutral)
        .disabled(pinned.is_some())
        .on_press(send(Msg::OpenAdd))
        .build(&ui.kit)
        .key("machines-add");
    let heading = row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(space::HAIR)
                .child(label(copy::TITLE, typography::HEADING, theme.text.heading).role("heading"))
                .child(label(copy::DETAIL, typography::SMALL, theme.text.label).wrap()),
        )
        .child(add);
    let body = match (&state.machines, &state.load) {
        (Some(machines), _) => list(app, ui, machines),
        (None, Load::Failed(reason)) => failed(ui, reason),
        (None, _) => loading(ui),
    };
    let section = col().w_full().gap(space::LG).child(heading);
    let section = match pinned {
        Some(address) => section.child(
            Callout::warning()
                .title(copy::PINNED_TITLE)
                .description(copy::pinned(address))
                .build(&ui.kit)
                .key("machines-pinned"),
        ),
        None => section,
    };
    section.child(body).key("machines")
}

fn loading(ui: &Ui) -> El {
    row()
        .items_center()
        .gap(space::MD)
        .child(Spinner::new().size(size::ICON).build(&ui.kit))
        .child(label(copy::LOADING, typography::SMALL, ui.theme.text.label))
        .role("status")
        .key("machines-loading")
}

fn failed(ui: &Ui, reason: &str) -> El {
    let retry = Button::new(connection::RETRY)
        .variant(ButtonVariant::Neutral)
        .on_press(send(Msg::Load))
        .build(&ui.kit)
        .key("machines-retry");
    Callout::danger()
        .description(format!("{reason}."))
        .action(retry)
        .role("alert")
        .build(&ui.kit)
        .key("machines-failed")
}

fn list(app: &AppState, ui: &Ui, machines: &Machines) -> El {
    let theme = &ui.theme;
    let state = &app.screens.settings.machines;
    let locked = !machines.selected.can_switch();
    let rows = col()
        .w_full()
        .radius(radius::LG)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(machine_row(
            ui,
            "local",
            connection::THIS_COMPUTER,
            copy::LOCAL_DETAIL,
            standing(ui, machines, &DaemonId::Local, connection::THIS_COMPUTER, locked),
            None,
        ));
    let rows = machines.saved.iter().fold(rows, |rows, machine| {
        let daemon = DaemonId::Saved(machine.id.clone());
        let forget = Button::new(copy::FORGET)
            .variant(ButtonVariant::Ghost)
            .help(copy::forget_label(&machine.label))
            .disabled(locked || state.forgetting.as_deref() == Some(machine.id.as_str()))
            .on_press(send(Msg::AskForget(machine.id.clone())))
            .build(&ui.kit)
            .key(forget_key(&machine.id));
        let rename = Button::new(copy::RENAME)
            .variant(ButtonVariant::Ghost)
            .help(copy::rename_title(&machine.label))
            .disabled(locked)
            .on_press(send(Msg::AskRename(machine.id.clone())))
            .build(&ui.kit)
            .key(rename_key(&machine.id));
        rows.child(machine_row(
            ui,
            &machine.id,
            &machine.label,
            &machine.address,
            standing(ui, machines, &daemon, &machine.label, locked),
            Some(row().items_center().gap(space::MD).child(rename).child(forget)),
        ))
    });
    if machines.saved.is_empty() {
        col().w_full().gap(space::MD).child(rows).child(
            col()
                .w_full()
                .gap(space::HAIR)
                .child(label(copy::NONE_TITLE, typography::BODY_STRONG, theme.text.heading))
                .child(label(copy::NONE_DETAIL, typography::SMALL, theme.text.label).wrap())
                .key("machines-none"),
        )
    } else {
        rows
    }
}

/// "In use" for the selected machine, a Switch button for the others.
fn standing(ui: &Ui, machines: &Machines, daemon: &DaemonId, name: &str, locked: bool) -> El {
    let key = match daemon {
        DaemonId::Local => "local",
        DaemonId::Saved(id) | DaemonId::EnvPinned(id) => id,
    };
    if machines.selected == *daemon {
        return status_pill(ui, StatusTone::Success, copy::IN_USE).key(format!("machine-in-use-{key}"));
    }
    Button::new(copy::SWITCH)
        .variant(ButtonVariant::Neutral)
        .help(copy::switch_label(name))
        .disabled(locked)
        .on_press(send(Msg::Switch(daemon.clone())))
        .build(&ui.kit)
        .key(format!("machine-switch-{key}"))
}

fn machine_row(
    ui: &Ui,
    key: &str,
    name: &str,
    address: &str,
    standing: El,
    forget: Option<El>,
) -> El {
    let theme = &ui.theme;
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(space::HAIR)
        .child(label(name, typography::BODY_STRONG, theme.text.heading).truncate())
        .child(label(address, typography::CODE_SMALL, theme.text.label).truncate());
    let actions = row().items_center().gap(space::MD).child(standing);
    let actions = match forget {
        Some(forget) => actions.child(forget),
        None => actions,
    };
    row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .px(space::XL)
        .py(space::LG)
        .child(words)
        .child(actions)
        .key(format!("machine-{key}"))
}
