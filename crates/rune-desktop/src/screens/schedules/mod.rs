//! The Schedules page: what runs by itself, when it runs next, how it went,
//! and one button that pauses everything.
//!
//! The machine's service keeps the times and starts the runs, with or without
//! this app. The page shows what `archductor schedule list` prints.

mod history;
mod state;
#[cfg(test)]
pub mod tests;
mod update;
mod view;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El};

use crate::screens::{Screen, host_setup};
use crate::state::{AppState, Route};
use crate::strings::schedules as copy;
use crate::ui::Ui;

pub use state::State;
use update::{Msg, update};

fn is_showing(app: &AppState) -> bool {
    matches!(app.nav.current(), Route::Schedules)
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Schedules)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, ui)
    }

    fn on_enter(app: &mut AppState) {
        host_setup::load_providers(app);
        update(app, Msg::Read);
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        if matches!(event, ArchcarEvent::SchedulesChanged {}) && is_showing(app) {
            update(app, Msg::Read);
        }
    }

    fn on_resync(app: &mut AppState) {
        if is_showing(app) {
            update(app, Msg::Read);
        }
    }
}
