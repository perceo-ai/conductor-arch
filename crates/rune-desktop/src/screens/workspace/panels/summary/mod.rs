//! The Summary panel: what is going on in the workspace, for whoever works
//! on it next. The branch's summary (agents keep it; a person can refresh,
//! edit or redraft it), what the current chat is keeping track of, the open
//! work (tasks and todos as one list), and agent sessions aiming at the
//! same files.

#[cfg(test)]
mod tests;
mod update;
mod view;
mod work;

use archductor_core::workspace_intel::{SessionOverlap, Summary, Task};
use rune::TextEdit;

use super::Resource;
use crate::domain::ChatId;
use crate::ui::AsyncAction;

pub use update::{Msg, update};
pub use view::view;

/// What the panel is doing, for the words shown while it runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Job {
    #[default]
    Refresh,
    Draft,
    Save,
    Task,
}

#[derive(Default)]
pub struct State {
    /// The workspace's own summary; `None` inside when there is none yet.
    pub summary: Resource<Option<Summary>>,
    pub tasks: Resource<Vec<Task>>,
    pub overlaps: Resource<Vec<SessionOverlap>>,
    /// What the current chat is keeping track of, when it keeps anything.
    pub chat: Resource<Option<String>>,
    /// The chat `chat` was read for.
    pub chat_id: Option<ChatId>,
    /// Counts the reads of `chat`. Only the latest one's answer is taken:
    /// an earlier one can land after it and is about a chat since left.
    pub chat_read: u64,
    /// The text being edited, while the editor is open. Typing never
    /// changes the saved summary, and a refresh never changes this.
    pub editor: Option<TextEdit>,
    /// How the last refresh, draft, save or status change went.
    pub action: AsyncAction,
    pub job: Job,
}
