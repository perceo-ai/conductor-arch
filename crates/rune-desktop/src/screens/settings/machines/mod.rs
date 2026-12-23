//! Machines: the saved connections, adding one, and copying or moving a
//! workspace between two.
//!
//! What other packages use:
//! - [`section`] is the Machines section of the settings screen.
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

#[cfg(test)]
mod tests;

use crate::state::AppState;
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
    &mut app.screens.settings
}

/// Draw whichever of this feature's dialogs is open.
pub fn overlays(app: &AppState, ui: &mut Ui) {
    add::dialog(app, ui);
    flow_view::dialog(app, ui);
}
