//! Machines: the saved connections, adding one, and copying or moving a
//! workspace between two.
//!
//! What other packages use:
//! - [`page`] is the Machines page of the settings screen; [`section`] is
//!   the list of machines on it.
//! - [`overlays`] draws the add-machine and progress dialogs. The shell
//!   calls it every frame, so they open over any screen.
//! - [`Msg::OpenAdd`] and [`Msg::Switch`] are what a machine switcher sends.
//! - [`workspace_entries`] is the copy and move items for a workspace's
//!   menu.

mod add;
mod flow;
mod flow_view;
mod state;
mod update;
mod view;
mod workspaces;

#[cfg(test)]
mod tests;

use rune::{El, col};

use crate::state::AppState;
use crate::theme::space;
use crate::ui::Ui;

pub use flow::{ask_move, copy_here, workspace_entries};
pub use state::{Adding, Flow, Form, Stage, State};
pub use update::{Msg, send, update};
pub use view::section;

/// The add-machine dialog's key.
pub const ADD_DIALOG: &str = "add-machine";
/// The copy and move progress dialog's key.
pub const FLOW_DIALOG: &str = "move-workspace";

fn state_mut(app: &mut AppState) -> &mut State {
    &mut app.screens.settings.machines
}

/// The Machines page of the settings screen: the section, then the
/// workspaces on the machine in use with their copy and move items.
pub fn page(app: &AppState, ui: &mut Ui) -> El {
    let page = col().w_full().gap(space::XXL).child(section(app, ui));
    match workspaces::list(app, ui) {
        Some(list) => page.child(list),
        None => page,
    }
}

/// Draw whichever of this feature's dialogs is open.
pub fn overlays(app: &AppState, ui: &mut Ui) {
    add::dialog(app, ui);
    flow_view::dialog(app, ui);
}
