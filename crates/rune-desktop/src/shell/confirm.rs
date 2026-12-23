//! The question asked before a command that is hard to undo or that leaves
//! this computer.

use rune::{Tx, row};
use rune_kit::{Button, ButtonVariant, Dialog};

use crate::commands;
use crate::state::AppState;
use crate::strings::commands as copy;
use crate::theme::{size, space};
use crate::ui::Ui;

pub fn view(app: &AppState, ui: &mut Ui) {
    let Some(ask) = commands::confirmation(app) else {
        return;
    };
    let cancel = Button::new(copy::CANCEL)
        .on_press(commands::cancel_confirmation)
        .build(&ui.kit)
        .key("confirm-cancel");
    let go = Button::new(ask.action)
        .variant(ButtonVariant::Submit)
        .on_press(|app: &mut AppState, tx: &mut Tx| commands::confirm(app, tx))
        .build(&ui.kit)
        .key("confirm-go");
    Dialog::alert("confirm", ask.title)
        .open(true)
        .description(ask.detail)
        .width(size::CONFIRM_WIDTH)
        .fit()
        .close_button(false)
        .on_close(commands::cancel_confirmation)
        .footer(row().gap(space::MD).child(cancel).child(go))
        .build(&ui.kit, &mut ui.overlays);
}
