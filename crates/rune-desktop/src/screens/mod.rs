//! Screens: what the main pane shows for each route.
//!
//! One folder per screen, `src/screens/<name>/`, exporting a `Registration`
//! type that implements [`Screen`]. The list below is the registry: adding a
//! screen is one new folder and one new line here. See
//! `docs/rune/ARCHITECTURE.md`, "Adding a screen".

#[macro_use]
mod registry;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::commands::CommandId;
use crate::state::{AppState, Route};
use crate::ui::Ui;

/// One screen. Implemented by a unit struct named `Registration` in the
/// screen's `mod.rs`.
pub trait Screen {
    /// The screen's own state. It lives at `app.screens.<name>` for the life
    /// of the app, so it survives navigating away and back.
    type State: Default;

    /// Whether this screen draws `route`. Exactly one screen claims each.
    fn handles(route: &Route) -> bool;

    /// The toolbar title for the current route.
    fn title(app: &AppState) -> String;

    /// Draw the main pane. Read `app`; change nothing.
    fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El;

    /// The route just became current. Start loading what the screen needs.
    fn on_enter(_app: &mut AppState) {}

    /// The daemon announced something. Called for every event, whether or
    /// not this screen is showing, so its state stays current.
    fn on_daemon_event(_app: &mut AppState, _event: &ArchcarEvent) {}

    /// The workspaces were just read afresh, and nothing changed while they
    /// were being read. Called for every screen, showing or not, before routes to
    /// workspaces that no longer exist are dropped. Bring what the screen
    /// holds about workspaces in line with `app.inventory`.
    fn on_inventory(_app: &mut AppState) {}

    /// The Archductors were read afresh. They are a list of their own, read
    /// apart from the workspaces, so this is not a reason to re-read
    /// anything about a workspace.
    fn on_archductors(_app: &mut AppState) {}

    /// Whether this screen can run `command` right now. Asked only while
    /// the screen is showing, and only for commands the shell does not
    /// handle itself (see `commands::run`). A command nobody can run is left
    /// out of the palette and its shortcut does nothing.
    fn can_run(_app: &AppState, _command: CommandId) -> bool {
        false
    }

    /// Run a command this screen said it [can run](Self::can_run).
    fn run_command(_app: &mut AppState, _command: CommandId, _tx: &mut Tx) {}

    /// The start of a frame, `now` seconds on the app's clock (virtual in
    /// tests). For work on a timer: keep the next due time in the screen's
    /// state, do the work once `now` reaches it, and ask to be woken with
    /// `tx.wake_at_key`. Called for every screen on every frame, so return
    /// at once when nothing is due. Return whether state changed.
    fn on_tick(_app: &mut AppState, _now: f64, _tx: &mut Tx) -> bool {
        false
    }

    /// Announcements were missed: the event stream had a gap and has no
    /// replay. Re-read whatever this screen keeps current from events.
    /// Called for every screen, showing or not.
    fn on_resync(_app: &mut AppState) {}
}

registry! {
    dashboard,
    attention,
    history,
    settings,
    achievements,
    usage,
    schedules,
    workspace,
    archductor,
    gallery,
    dialogs,
    host_setup,
}

#[cfg(test)]
mod tests {
    use super::claimants;
    use crate::state::Route;

    #[test]
    fn every_route_is_drawn_by_exactly_one_screen() {
        let routes = [
            Route::Dashboard,
            Route::Attention,
            Route::History,
            Route::Settings,
            Route::Achievements,
            Route::Usage,
            Route::Schedules,
            Route::Workspace { name: "any".into() },
            Route::Archductor { id: 1 },
            Route::Gallery,
            Route::HostSetup,
        ];
        for route in routes {
            assert_eq!(
                claimants(&route).len(),
                1,
                "{route:?}: {:?}",
                claimants(&route)
            );
        }
    }
}
