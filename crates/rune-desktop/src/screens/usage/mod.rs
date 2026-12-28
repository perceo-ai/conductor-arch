//! The usage page: how much of each plan is left, and what agents used over
//! the last days, by day, agent, model, workspace and chat.
//!
//! The machine's service adds up; this page only words and draws it, so it
//! shows what `archductor archcar usage-summary` prints.

mod chart;
mod state;
mod tables;
#[cfg(test)]
mod tests;
mod update;
mod view;

use rune::{Cx, El};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::usage as copy;
use crate::ui::Ui;

pub use state::{Period, State};
use update::{Msg, update};

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Usage)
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

    fn on_resync(app: &mut AppState) {
        if matches!(app.nav.current(), Route::Usage) {
            update(app, Msg::Enter);
        }
    }
}
