//! A click on a notification leads to the chat it is about.
//!
//! A click can come before the app is ready for it: one on a notification
//! left over from an earlier run starts the app, and nothing has been read
//! yet. So a click is a wish kept in state, tried again as each list lands,
//! and dropped once it is granted or cannot be.

use super::find::{self, Home};
use crate::daemon::DaemonError;
use crate::domain::ChatId;
use crate::os::alerts::Clicked;
use crate::screens::workspace::chat_tabs;
use crate::state::{AppState, List, Route};
use crate::strings::alerts as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update as shell;

/// A chat someone asked for that is not on show yet.
#[derive(Debug)]
pub(super) struct Opening {
    thread_id: i64,
    /// Whose chat it is, once that is known.
    home: Option<Home>,
    /// The daemon is being asked whose chat it is.
    asking: bool,
    /// The lists were read again because this chat's home was not in them.
    read_again: bool,
}

const fn wish(app: &mut AppState) -> &mut Option<Opening> {
    &mut app.screens.workspace.alerts.opening
}

/// Someone clicked a notification.
pub fn open(app: &mut AppState, clicked: &Clicked) {
    // About no chat: coming to the front is all there is to do.
    let Some(thread_id) = clicked.thread_id else {
        return;
    };
    // Chat numbers are per machine. The same number here is another chat.
    let elsewhere = clicked
        .machine
        .as_ref()
        .is_some_and(|machine| *machine != app.daemon.identity());
    if elsewhere {
        let toast = Toast::info(copy::OTHER_MACHINE).detail(copy::OTHER_MACHINE_HELP);
        return overlay::toast(app, toast);
    }
    go(app, thread_id, None);
}

/// Go to chat `thread_id`. `home` is whose it is, when the caller knows.
pub(super) fn go(app: &mut AppState, thread_id: i64, home: Option<Home>) {
    // The newest wish is the one that counts.
    *wish(app) = Some(Opening {
        thread_id,
        home,
        asking: false,
        read_again: false,
    });
    advance(app);
}

/// Go to chat `thread_id`, in `workspace` when the caller knows it. A chat
/// that is gone says so.
pub fn open_chat(app: &mut AppState, thread_id: i64, workspace: Option<&str>) {
    go(app, thread_id, workspace.and_then(Home::workspace));
}

/// Show the chat that was asked for, if the app can by now. Called when it
/// is asked for and whenever a list lands.
pub fn advance(app: &mut AppState) {
    let Some(mut opening) = wish(app).take() else {
        return;
    };
    let home = opening.home.take();
    let Some(home) = home.or_else(|| find::known(app, opening.thread_id)) else {
        return ask(app, opening);
    };
    let list = match &home {
        Home::Archductor(archductor) => {
            let id = archductor.id;
            if app.inventory.archductor(id).is_some() {
                return shell::update(app, shell::Msg::Navigate(Route::Archductor { id }));
            }
            List::Archductors
        }
        Home::Workspace(name) => {
            if chat_tabs::go_to(app, name, ChatId(opening.thread_id)) {
                return;
            }
            List::Workspaces
        }
    };
    let listed = app.inventory.has(list);
    if listed && opening.read_again {
        return overlay::toast(app, Toast::info(copy::CHAT_GONE));
    }
    opening.home = Some(home);
    opening.read_again = listed;
    *wish(app) = Some(opening);
    // Not listed yet means the app is still starting, and the list is on
    // its way.
    if listed {
        shell::update(app, shell::Msg::Refresh);
    }
}

fn ask(app: &mut AppState, mut opening: Opening) {
    let thread_id = opening.thread_id;
    let asked = std::mem::replace(&mut opening.asking, true);
    *wish(app) = Some(opening);
    if !asked {
        find::ask(app, thread_id, move |app, home| answered(app, thread_id, home));
    }
}

fn answered(app: &mut AppState, thread_id: i64, home: Result<Option<Home>, DaemonError>) {
    // Another click came since, or a list landed first and settled it.
    let same = |opening: &mut Opening| opening.thread_id == thread_id && opening.asking;
    let Some(mut opening) = wish(app).take_if(same) else {
        return;
    };
    match home {
        Ok(Some(home)) => {
            opening.home = Some(home);
            opening.asking = false;
            *wish(app) = Some(opening);
            advance(app);
        }
        Ok(None) => overlay::toast(app, Toast::info(copy::CHAT_GONE)),
        Err(DaemonError::Superseded) => {}
        // The background service is still starting: asked again when the
        // first list lands.
        Err(_) if !app.inventory.has(List::Workspaces) => {
            opening.asking = false;
            *wish(app) = Some(opening);
        }
        Err(error) => {
            let toast = Toast::error(copy::NOT_OPENED).detail(&error.to_string());
            overlay::toast(app, toast);
        }
    }
}
