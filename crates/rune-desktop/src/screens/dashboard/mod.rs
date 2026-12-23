//! The Dashboard: every workspace on a board, a column per stage, with the
//! background-task strip above it. See PARITY.md, WP-21.

mod card;
mod model;
mod seams;
mod state;
mod tasks;
mod update;
mod view;

#[cfg(test)]
mod tests;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Cx, El, Tx};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::dashboard as copy;
use crate::ui::Ui;

pub use state::State;
pub use update::{Msg, update};

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Dashboard)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, ui)
    }

    fn on_enter(app: &mut AppState) {
        update(app, Msg::LoadTasks);
    }

    fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
        if let ArchcarEvent::BackgroundTaskUpdated { task } = event {
            update(app, Msg::TaskChanged(Box::new(task.clone())));
        }
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        update::poll(app, now, tx)
    }

    fn on_resync(app: &mut AppState) {
        update(app, Msg::LoadTasks);
    }
}
