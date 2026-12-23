//! The native menu bar, built from the command table.
//!
//! macOS shows it; its standard Edit and Window menus stay as the system
//! provides them, and these items join the menus named here. Windows and
//! Linux draw no menu bar, as before: the palette and the shortcut list are
//! how commands are found there.

use rune::{MenuItem, Shortcut, Tx};

use super::{COMMANDS, Command, CommandId, Group, invoke, keymap};
use crate::settings::Keymap as Overrides;
use crate::state::AppState;
use crate::strings::commands as copy;

/// The menu a command sits in. `None` is the application menu, where macOS
/// keeps Settings.
const fn menu(command: &Command) -> Option<&'static str> {
    match command.group {
        Group::General => match command.id {
            CommandId::GoToSettings => None,
            CommandId::AddRepository | CommandId::NewArchductor => Some(copy::MENU_FILE),
            _ => Some(copy::GROUP_VIEW),
        },
        Group::Go => Some(copy::GROUP_GO),
        Group::View => Some(copy::GROUP_VIEW),
        Group::Workspace | Group::Chat => Some(copy::MENU_FILE),
        Group::PullRequest => Some(copy::GROUP_PULL_REQUEST),
    }
}

/// Every command as a menu item, in table order.
///
/// A command that must not fire while typing gets no key equivalent: the
/// system hands an equivalent to the menu before the text field sees it.
/// Its shortcut still works through the keymap, which knows where focus is.
#[must_use]
pub fn items(overrides: &Overrides) -> Vec<MenuItem<AppState>> {
    COMMANDS
        .iter()
        .map(|command| {
            let id = command.id;
            let item =
                MenuItem::with_action(command.label, move |app: &mut AppState, tx: &mut Tx| {
                    invoke(app, tx, id);
                })
                .id(id.id());
            let item = match menu(command) {
                Some(title) => item.menu(title),
                None => item,
            };
            match equivalent(overrides, command) {
                Some(shortcut) => item.key_equivalent(shortcut).keys_first(),
                None => item,
            }
        })
        .collect()
}

fn equivalent(overrides: &Overrides, command: &Command) -> Option<Shortcut> {
    if !command.while_typing {
        return None;
    }
    keymap::keys(overrides, command.id)
        .first()?
        .to_string()
        .parse()
        .ok()
}
