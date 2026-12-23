//! Screens: what the main pane shows for each route.
//!
//! One folder per screen, `src/screens/<name>/`, exporting a `Registration`
//! type that implements [`Screen`]. The list below is the registry: adding a
//! screen is one new folder and one new line here. See
//! `docs/rune/ARCHITECTURE.md`, "Adding a screen".

#[macro_use]
mod registry;
#[macro_use]
pub mod placeholder;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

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

    /// Announcements were missed: the event stream had a gap and has no
    /// replay. Re-read whatever this screen keeps current from events.
    /// Called for every screen, showing or not.
    fn on_resync(_app: &mut AppState) {}

    /// The start of a frame, with the window's clock in seconds. For work
    /// that waits on time (a rate limit, a delayed hint) or needs the
    /// frame's `Tx` (scrolling). Ask for a later call with `tx.wake_at(..)`.
    /// Return true when state the view reads changed.
    fn on_poll(_app: &mut AppState, _clock: f64, _tx: &mut Tx) -> bool {
        false
    }
}

registry! {
    dashboard,
    attention,
    history,
    settings,
    achievements,
    workspace,
    archductor,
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
            Route::Workspace { name: "any".into() },
            Route::Archductor { id: 1 },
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
