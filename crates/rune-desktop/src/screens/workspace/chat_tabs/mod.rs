//! The chat tabs of a workspace (PARITY.md WP-12): the strip across the top
//! of the chat panel, the menu that brings closed chats back, the screen a
//! new chat opens on, and forking a chat from a message.
//!
//! - `model`: what a tab shows, worked out from state.
//! - `background`: what a tab knows of a chat the timeline has not opened.
//! - `stopped`: which chats stopped and wait for a person.
//! - `update`: opening, choosing and closing a chat.
//! - `closed`, `closed_menu`: the closed chats of a workspace.
//! - `context`, `intro`: what a new chat can start with, and picking it.
//! - `fork`: copying a chat up to a message.
//! - `turn_footer`: the time and the menu under each finished turn.
//! - `strip`, `center`: drawing the strip and what it switches between.
//! - `hooks`: what the workspace screen's own hooks mean here.
//! - `seams`: where this package meets ones that have not landed.
//!
//! Which chat a pane shows is not kept here: that is `prefs.view(daemon)
//! .last_chats`, read through `chats::selected`. This module only changes it.

mod at_work;
mod background;
mod center;
mod closed;
mod closed_menu;
pub mod context;
pub mod fork;
mod hooks;
mod intro;
mod model;
pub mod seams;
mod state;
pub mod stopped;
mod strip;
pub mod turn_footer;
mod update;

#[cfg(test)]
mod tests;

pub use at_work::sync as sync_agents_at_work;
pub use center::view;
pub use hooks::{
    can_run, chat_covered, diff_showing, file_opened, on_daemon_event, on_inventory, on_listed, on_resync, on_tick,
    run_command,
};
pub use model::asking_in;
pub use state::State;
pub use update::{Msg, go_to, update};

/// Whether `chat` is a tab of an open workspace, so that a subagent's work
/// can open in one beside it.
#[must_use]
pub fn has_tabs(app: &crate::state::AppState, chat: crate::domain::ChatId) -> bool {
    model::workspace_of(app, chat).is_some()
}
