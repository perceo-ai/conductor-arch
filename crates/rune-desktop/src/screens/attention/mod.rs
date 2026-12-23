//! The attention screen: one ranked list of what needs a person, across
//! every workspace. The daemon derives and orders it; this screen shows it
//! in three tiers and opens what a row points at.

mod model;
mod state;
#[cfg(test)]
mod tests;
mod update;
mod view;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::attention as copy;
use crate::ui::Ui;

pub use state::State;
pub use update::{Msg, update};

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Attention)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, ui)
    }

    fn on_enter(app: &mut AppState) {
        update(app, Msg::Enter);
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        update::on_daemon_event(app, event);
    }

    fn on_resync(app: &mut AppState) {
        update::on_resync(app);
    }

    fn on_tick(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
        update::poll(app, clock, tx)
    }
}
