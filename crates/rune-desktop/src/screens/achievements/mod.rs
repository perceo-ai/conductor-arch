//! The achievements screen: a deliberately unserious page. Badges by tier,
//! progress towards the next one, and which workspace names you have met.

mod cards;
mod model;
mod state;
#[cfg(test)]
mod tests;
mod update;
mod view;

use rune::{Cx, El, Tx};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::achievements as copy;
use crate::ui::Ui;

pub use state::State;
pub use update::{Msg, update};

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Achievements)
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

    fn on_tick(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
        update::poll(app, clock, tx)
    }
}
