//! What views and the rules ask about a chat: where it is, and what mark it
//! carries.

use super::super::chats;
use super::super::update::layout;
use crate::domain::alerts::Mark;
use crate::state::{AppState, Route};

/// Whether chat `thread_id` is drawn in the window: in a workspace pane, or
/// as the chat of the Archductor on show.
#[must_use]
pub fn on_screen(app: &AppState, thread_id: i64) -> bool {
    // A file open over the chat will count as not on screen once the chat
    // and the file tab share a panel. Today nothing covers a chat.
    match app.nav.current() {
        Route::Workspace { .. } => chats::on_screen(app).contains(&thread_id),
        Route::Archductor { id } => archductor_chat(app, *id) == Some(thread_id),
        _ => false,
    }
}

/// Whether the person is looking at chat `thread_id`: it is the chat of the
/// pane with focus, in a window with focus.
#[must_use]
pub fn viewing(app: &AppState, thread_id: i64) -> bool {
    app.os.window_focused
        && match app.nav.current() {
            Route::Workspace { .. } => focused_chat(app) == Some(thread_id),
            Route::Archductor { id } => archductor_chat(app, *id) == Some(thread_id),
            _ => false,
        }
}

fn archductor_chat(app: &AppState, id: i64) -> Option<i64> {
    app.inventory
        .archductor(id)
        .map(|archductor| archductor.thread_id)
}

fn focused_chat(app: &AppState) -> Option<i64> {
    let layout = layout(app);
    let workspace = *layout.workspaces.get(layout.focused)?;
    let listed = app.screens.workspace.chats.get(&workspace)?;
    chats::selected(app, listed, workspace).map(|chat| chat.id.0)
}

/// The name of the workspace chat `thread_id` is in, when the app knows.
#[must_use]
pub(super) fn place(app: &AppState, thread_id: i64) -> Option<&str> {
    let workspace = &app.screens.workspace;
    let pane = workspace.chats.iter().find_map(|(id, listed)| {
        let here = listed.threads.iter().any(|chat| chat.id.0 == thread_id);
        here.then_some(*id)
    });
    let facts = app.inventory.workspaces();
    pane.and_then(|id| facts.iter().find(|facts| facts.id == id))
        .map(|facts| facts.name.as_str())
        .or_else(|| workspace.alerts.places.get(&thread_id).map(String::as_str))
}

/// What chat `thread_id`'s tab says about it, if anything. A chat that went
/// back to work says so itself, so it carries no mark.
#[must_use]
pub fn mark(app: &AppState, thread_id: i64) -> Option<Mark> {
    let workspace = &app.screens.workspace;
    let asking = workspace
        .chat
        .chat(thread_id)
        .is_some_and(|chat| !chat.interactions.is_empty());
    if asking {
        return Some(Mark::NeedsInput);
    }
    let alerts = &workspace.alerts;
    (alerts.unseen.contains(&thread_id) && !alerts.edges.was_busy(thread_id))
        .then_some(Mark::Finished)
}

/// Whether a chat in workspace `name` finished and has not been looked at.
#[must_use]
pub fn workspace_finished(app: &AppState, name: &str) -> bool {
    let unseen = &app.screens.workspace.alerts.unseen;
    unseen.iter().any(|thread_id| {
        place(app, *thread_id) == Some(name) && mark(app, *thread_id) == Some(Mark::Finished)
    })
}
