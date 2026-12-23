//! History: every workspace, archived ones included, most urgent first.
//! Where an archived workspace is restored. See PARITY.md, WP-21.

mod model;
mod state;
mod update;
mod view;

#[cfg(test)]
mod tests;

use rune::{Cx, El};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::history as copy;
use crate::ui::Ui;

pub use state::{Filter, State};
pub use update::{Msg, update};

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::History)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, ui)
    }
}
