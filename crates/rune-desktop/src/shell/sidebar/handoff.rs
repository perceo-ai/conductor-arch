//! Doors from the sidebar into parts of the app that other work packages
//! are still building. Each control is drawn and wired here; what it opens
//! arrives with its owner. Until then [`open`] says so, and the request it
//! was given is the contract the owner picks up.
//!
//! Replace one arm at a time: when a package lands, its arm calls into it
//! and the stand-in toast goes away with the last one.

use crate::state::AppState;
use crate::strings::sidebar_menus as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// Where a split puts the workspace it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitSide {
    Right,
    Down,
}

/// Something the sidebar asks another part of the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handoff {
    /// The add-repository dialog (WP-20).
    AddRepository,
    /// The new-workspace dialog, for this repository (WP-20).
    NewWorkspace { repository: String },
    /// The new-Archductor dialog (WP-23).
    NewArchductor,
    /// The target editor of this Archductor (WP-23).
    EditTargets { archductor: i64 },
    /// The add-machine dialog (WP-26).
    AddMachine,
    /// This workspace in a new pane beside the current one (WP-07).
    OpenInSplit { workspace: String, side: SplitSide },
    /// Move this workspace to a saved machine, by its id (WP-26).
    Transfer { workspace: String, machine: String },
    /// Copy this workspace from the connected machine to this computer
    /// (WP-26).
    CopyHere { workspace: String },
}

/// The last request made, kept so a test can see what a control asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requested(pub Option<Handoff>);

pub fn open(app: &mut AppState, handoff: Handoff) {
    app.shell.sidebar_state.requested = Requested(Some(handoff));
    overlay::toast(app, Toast::info(copy::NOT_REBUILT));
}

/// A handler that asks for `handoff`.
pub fn ask(handoff: Handoff) -> impl Fn(&mut AppState) + 'static {
    move |app| open(app, handoff.clone())
}
