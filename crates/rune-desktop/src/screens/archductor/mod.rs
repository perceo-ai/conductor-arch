//! An Archductor: a manager chat that belongs to no workspace, and the
//! workspaces and chats it watches (WP-23).
//!
//! - `view`, `chips`: the page: who it is, what it watches, its one chat.
//! - `composer`: a stand-in for the WP-11 composer.
//! - `dialogs`, `forms`, `picker`: new Archductor, and what one watches.
//! - `selection`, `catalog`: what is picked, and what there is to pick.
//! - `watch_card`: watch updates drawn as cards in the chat; they are
//!   read by `domain::archductor_watch`.
//!
//! The Archductors themselves are `app.inventory.archductors()`; the shell
//! reads them again whenever the daemon says they changed.

mod catalog;
mod chips;
mod composer;
mod dialogs;
mod forms;
mod picker;
mod selection;
mod state;
mod update;
mod view;
pub mod watch_card;

#[cfg(test)]
mod tests;

use rune::{Cx, El};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings;
use crate::ui::Ui;

pub use dialogs::view as dialogs;
pub use state::State;
pub use update::{Msg, update};

/// The chat the page is showing, for the timeline to keep current. The
/// workspace screen adds it to the chats its panes show.
#[must_use]
pub fn chat_on_screen(app: &AppState) -> Option<i64> {
    update::on_show(app).map(|archductor| archductor.thread_id)
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Archductor { .. })
    }

    fn title(app: &AppState) -> String {
        update::on_show(app).map_or_else(
            || strings::sidebar::ARCHDUCTORS.to_owned(),
            |archductor| archductor.name.clone(),
        )
    }

    fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, ui)
    }

    fn on_enter(app: &mut AppState) {
        if let Route::Archductor { id } = app.nav.current() {
            let id = *id;
            update(app, Msg::Enter(id));
        }
    }

    fn on_inventory(app: &mut AppState) {
        // A draft for an Archductor that is gone has nowhere to be sent.
        let inventory = &app.inventory;
        app.screens
            .archductor
            .drafts
            .retain(|id, _| inventory.archductor(*id).is_some());
    }
}
