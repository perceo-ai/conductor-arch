//! Whether an Archductor speaks for a chat right now.
//!
//! The app's list says who watches what, but not whether an Archductor is
//! still up: nothing announces that. So before a watched chat is kept quiet
//! the daemon is asked again. Any doubt is settled by making the noise.

use archductor_core::archductors::looked_after;

use crate::daemon::{DaemonError, inventory};
use crate::state::AppState;

/// A chat and the workspace it is in.
pub(super) type Placed = (String, i64);

/// Run `then` with those of `chats` an Archductor that is running looks
/// after. It runs at once when no Archductor watches any of them, and not at
/// all when the app has moved to another machine meanwhile.
pub(super) fn spoken_for(
    app: &mut AppState,
    chats: Vec<Placed>,
    then: impl FnOnce(&mut AppState, &[i64]) + Send + 'static,
) {
    let watched: Vec<Placed> = chats
        .into_iter()
        .filter(|(workspace, chat)| app.inventory.watched(workspace, *chat))
        .collect();
    if watched.is_empty() {
        return then(app, &[]);
    }
    app.daemon.clone().run(inventory::archductors, move |app, listed| {
        let archductors = match listed {
            Ok(archductors) => archductors,
            Err(DaemonError::Superseded) => return,
            Err(_) => Vec::new(),
        };
        let quiet: Vec<i64> = watched
            .iter()
            .filter(|(workspace, chat)| looked_after(&archductors, workspace, *chat))
            .map(|(_, chat)| *chat)
            .collect();
        then(app, &quiet);
    });
}
