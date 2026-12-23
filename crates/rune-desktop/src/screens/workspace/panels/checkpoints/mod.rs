//! The Checkpoints panel: remember the workspace's files as they are,
//! compare a checkpoint with the files now, go back to one, delete one.

#[cfg(test)]
mod tests;
mod update;
mod view;

use archductor_core::workspace::Checkpoint;
use rune::TextEdit;

use super::Resource;
use crate::strings::checkpoints as copy;
use crate::ui::AsyncAction;

pub use update::{Msg, update};
pub use view::view;

/// A checkpoint's difference from the working tree.
pub struct Diff {
    pub text: String,
    /// The daemon cut it short.
    pub truncated: bool,
}

/// The one comparison that is open.
pub struct Comparison {
    pub checkpoint: i64,
    pub diff: Resource<Diff>,
}

#[derive(Default)]
pub struct State {
    /// Newest first, as the daemon lists them.
    pub list: Resource<Vec<Checkpoint>>,
    /// What is typed in the message field.
    pub draft: TextEdit,
    /// How the last create, restore or delete went.
    pub action: AsyncAction,
    pub comparison: Option<Comparison>,
}

impl State {
    fn find(&self, checkpoint: i64) -> Option<&Checkpoint> {
        self.list.value()?.iter().find(|have| have.id == checkpoint)
    }
}

/// What to call a checkpoint: its message, or a stand-in for an empty one.
fn title(checkpoint: &Checkpoint) -> &str {
    match checkpoint.message.trim() {
        "" => copy::NO_MESSAGE,
        message => message,
    }
}
