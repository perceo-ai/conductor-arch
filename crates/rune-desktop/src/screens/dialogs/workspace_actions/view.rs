//! How the workspace-actions dialog is drawn: one titled section per kind
//! of change, each with its own buttons and its own place for a refusal.

use rune::col;
use rune_kit::{Button, ButtonVariant};

use super::{Form, KEY, sections};
use crate::state::AppState;
use crate::strings::dialog as dialog_copy;
use crate::strings::dialogs::workspace_actions as copy;
use crate::theme::space;
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{Ui, overlay};

pub fn view(app: &AppState, form: &Form, opener: Option<&str>, ui: &mut Ui) {
    if !app.overlays.is_open(KEY) {
        return;
    }
    let parts = [
        sections::name(form, ui),
        sections::branch(form, ui),
        sections::links(app, form, ui),
        sections::agent(app, form, ui),
        sections::remove(app, form, ui),
    ];
    let body = col().w_full().gap(space::XXL).children(parts);
    // Nothing here is one form with one answer, so the foot only closes.
    let done = Button::new(dialog_copy::CLOSE)
        .variant(ButtonVariant::Neutral)
        .on_press(overlay::close(KEY))
        .build(&ui.kit)
        .key("workspace-actions-done");
    let dialog = Dialog::new(KEY, &copy::title(&form.workspace))
        .width(DialogWidth::Wide)
        .scrollable()
        .child(body)
        .action(done);
    match opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}
