//! An Archductor: a manager chat that belongs to no workspace, and the
//! workspaces and chats it watches (WP-23).
//!
//! - `view`, `chips`: the page: who it is, what it watches, its one chat.
//! - `actions`: its status, and behind it what it did lately.
//! - `decisions`: what it asked the person to decide, as cards over the
//!   message field.
//! - `chat`: where its chat lives, for the workspace composer drawn under it.
//! - `dialogs`, `forms`, `picker`: new Archductor, and what one watches.
//! - `selection`, `catalog`: what is picked, and what there is to pick.
//! - `watch_card`: watch updates drawn as cards in the chat; they are
//!   read by `domain::archductor_watch`.
//!
//! The Archductors themselves are `app.inventory.archductors()`; the shell
//! reads them again whenever the daemon says they changed.

mod actions;
pub mod catalog;
mod chat;
mod chips;
mod decisions;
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

use rune::{Cx, El, Tx};

use crate::commands::CommandId;
use crate::screens::Screen;
use crate::screens::workspace::composer;
use crate::state::{AppState, Route};
use crate::strings;
use crate::ui::Ui;

pub use chat::{agent_is_fixed, chat_changed, chat_home};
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

    fn on_archductors(app: &mut AppState) {
        decisions::forget_settled(app);
        // What is known of a chat whose Archductor is gone is of no use.
        let kept = app.inventory.archductors();
        let chats = &mut app.screens.archductor.chats;
        chats.retain(|chat, _| kept.iter().any(|archductor| archductor.thread_id == *chat));
    }

    fn on_resync(app: &mut AppState) {
        if let Some(id) = update::on_show(app).map(|archductor| archductor.id) {
            chat::load(app, id);
        }
    }

    fn can_run(app: &AppState, command: CommandId) -> bool {
        update::on_show(app).is_some() && composer::can_run(app, command)
    }

    fn run_command(app: &mut AppState, command: CommandId, tx: &mut Tx) {
        if update::on_show(app).is_some() {
            composer::run_command(app, command, tx);
        }
    }
}
