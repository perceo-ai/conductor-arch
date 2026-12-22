//! The keyboard shortcut list: every command, grouped, with the keys it has
//! now. Changing them belongs to Settings.

use rune::{El, col, row};
use rune_kit::{Dialog, Keybind};

use crate::commands::{self, COMMANDS, Command, Group};
use crate::state::AppState;
use crate::strings::shortcuts as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    pub open: bool,
}

pub const fn toggle(app: &mut AppState) {
    app.shell.shortcuts.open = !app.shell.shortcuts.open;
}

const fn close(app: &mut AppState) {
    app.shell.shortcuts.open = false;
}

pub fn view(app: &AppState, ui: &mut Ui) {
    let open = app.shell.shortcuts.open;
    let (width, height) = size::SHORTCUTS;
    let dialog = Dialog::new("shortcuts", copy::TITLE)
        .open(open)
        .width(width)
        .height(height)
        .body_padded(true)
        .body_scrollable(true)
        // Our own close button: the kit's is smaller than a pointer target
        // may be.
        .close_button(false)
        .header_action(
            ui::icon_button(&icons::X, copy::CLOSE)
                .on_press(close)
                .build(&ui.kit)
                .key("shortcuts-close"),
        )
        .on_close(close);
    let dialog = if open {
        let note = ui::label(
            &copy::hold_for_hints(&commands::keymap::alt_keycap()),
            typography::SMALL,
            ui.theme.text.faint,
        )
        .wrap()
        .key("shortcuts-note");
        let body = Group::ALL
            .iter()
            .fold(col().gap(space::XL).child(note), |body, group| {
                body.child(section(app, ui, *group))
            });
        dialog.child(body)
    } else {
        dialog
    };
    dialog.build(&ui.kit, &mut ui.overlays);
}

fn section(app: &AppState, ui: &Ui, group: Group) -> El {
    let heading = ui::label(group.title(), typography::OVERLINE, ui.theme.text.label)
        .role("heading")
        .pb(space::XS);
    COMMANDS
        .iter()
        .filter(|command| command.group == group)
        .fold(
            col()
                .key(format!("shortcuts-{group:?}"))
                .role("list")
                .label(group.title())
                .child(heading),
            |list, command| list.child(line(app, ui, command)),
        )
}

fn line(app: &AppState, ui: &Ui, command: &Command) -> El {
    let keys = commands::keymap::keys(&app.prefs.keymap, command.id);
    let spoken = if keys.is_empty() {
        copy::UNASSIGNED.to_owned()
    } else {
        copy::alternatives(
            &keys
                .iter()
                .map(rune::KeySequence::label)
                .collect::<Vec<_>>(),
        )
    };
    let line = row()
        .key(format!("shortcut-{}", command.id.id()))
        .role("listitem")
        .label(copy::hint(command.label, &spoken))
        .h(ui.theme.density.row + space::XS)
        .gap(space::MD)
        .center_y()
        .child(ui::label(command.label, typography::BODY, ui.theme.text.body).grow(1.0));
    if keys.is_empty() {
        return line.child(ui::label(
            copy::UNASSIGNED,
            typography::CAPTION,
            ui.theme.text.faint,
        ));
    }
    keys.iter().fold(line, |line, sequence| {
        line.child(Keybind::new(&sequence.keycaps()).build(&ui.kit))
    })
}
