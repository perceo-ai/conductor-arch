//! The Context panel: notes and files kept with the branch for its agents
//! to read. Add one, pinned or not; remove one.

#[cfg(test)]
mod tests;
mod update;
mod view;

use archductor_core::workspace_intel::ContextAttachment;
use rune::TextEdit;

use super::Resource;
use crate::domain::context::ContextKind;
use crate::ui::AsyncAction;

pub use update::{Msg, update};
pub use view::view;

pub struct State {
    pub list: Resource<Vec<ContextAttachment>>,
    /// The kind the next entry will be added as.
    pub kind: ContextKind,
    /// What is typed in the field.
    pub draft: TextEdit,
    /// How the last add or remove went.
    pub action: AsyncAction,
    /// Whether that action was a removal, for the words shown while it runs.
    pub removing: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            list: Resource::default(),
            kind: ContextKind::Note,
            draft: TextEdit::default(),
            action: AsyncAction::Idle,
            removing: false,
        }
    }
}
