//! The setup gate: a dialog the shell draws above every screen while the
//! connected machine is not ready to run agents.
//!
//! It cannot be dismissed. It has no close button, Escape does nothing and a
//! press outside does nothing, because behind it nothing works. The three
//! ways out are the ones it offers: check again once the tools are there,
//! put off a file-access request ("Not now"), or leave a machine that is not
//! ready for this computer. The last matters most: without it, a person
//! connected to a machine missing its tools could only recover from a
//! terminal, since the screen that switches machines is behind the gate.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::view::{check_again, problem, rows};
use super::{GateKind, file_access, not_now};
use crate::daemon::DaemonId;
use crate::state::AppState;
use crate::strings::host_setup::readiness as copy;
use crate::theme::{size, space, typography};
use crate::ui::{Ui, label};
use crate::update::{Msg, send};

/// The gate's key in the element tree. Its parts are keyed from it.
pub const KEY: &str = "setup-gate";

/// Draw the gate into the overlay layer, when there is a reason to.
pub fn draw(app: &AppState, ui: &mut Ui) {
    let state = &app.screens.host_setup.readiness;
    let remote = app.daemon.is_remote();
    let Some(kind) = state.gate(remote) else {
        return;
    };
    let Some(report) = state.report.value() else {
        return;
    };
    let theme = ui.theme;
    let machine = app.daemon.label();
    let description = match kind {
        GateKind::Local => copy::GATE_LOCAL.to_owned(),
        GateKind::FileAccess => copy::GATE_FILE_ACCESS.to_owned(),
        GateKind::Remote => copy::gate_remote(&machine),
    };
    let can_switch = app.daemon.identity().can_switch();

    let mut body: Vec<El> = Vec::new();
    // The file-access gate is about folders alone; every other row is ready
    // and listing them would bury the one thing asked for.
    if kind != GateKind::FileAccess {
        body.push(rows(app, ui, KEY, report));
    }
    body.extend(file_access::card(app, ui, KEY, &report.denied));
    if kind != GateKind::FileAccess && !report.feedback.is_empty() {
        body.push(
            label(&report.feedback, typography::SMALL, theme.text.label)
                .wrap()
                .w_full()
                .role("status")
                .key(format!("{KEY}-feedback")),
        );
    }
    body.extend(problem(ui, KEY, report));
    if let Some(reason) = state.report.error() {
        body.push(
            label(reason, typography::SMALL, theme.status.error)
                .wrap()
                .w_full()
                .role("status")
                .key(format!("{KEY}-problem")),
        );
    }
    if kind == GateKind::Remote && !can_switch {
        body.push(
            label(copy::PINNED, typography::SMALL, theme.text.label)
                .wrap()
                .w_full()
                .key(format!("{KEY}-pinned")),
        );
    }

    let mut buttons: Vec<El> = Vec::new();
    if report.file_access_only() {
        buttons.push(
            Button::new(copy::NOT_NOW)
                .variant(ButtonVariant::Ghost)
                .on_press(not_now)
                .build(&ui.kit)
                .key(format!("{KEY}-not-now")),
        );
    }
    if kind == GateKind::Remote && can_switch {
        buttons.push(
            Button::new(copy::USE_THIS_COMPUTER)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Msg::SwitchMachine(DaemonId::Local)))
                .build(&ui.kit)
                .key(format!("{KEY}-use-this-computer")),
        );
    }
    // Focus starts on the action that can clear the gate.
    buttons.push(
        check_again(ui, KEY, state.report.is_loading(), ButtonVariant::Contrast).autofocus(),
    );

    // No `on_close`: the kit then offers no way to dismiss it, and keeps
    // focus inside for as long as it is drawn.
    rune_kit::Dialog::new(KEY, copy::GATE_TITLE)
        .open(true)
        .modal(true)
        .width(size::DIALOG_WIDE)
        .fit()
        .close_button(false)
        .description(description)
        .child(
            col()
                .w_full()
                .px(space::XL)
                .pb(space::LG)
                .gap(space::LG)
                .children(body),
        )
        .footer(
            row()
                .w_full()
                .gap(space::MD)
                .padding(space::XL)
                .justify_end()
                .children(buttons),
        )
        .build(&ui.kit, &mut ui.overlays);
}
