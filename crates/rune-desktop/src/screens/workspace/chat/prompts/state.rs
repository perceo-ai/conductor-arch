//! What a chat remembers about the ask on show. Lives in each
//! [`Chat`](super::super::Chat), as `prompt`.

use super::wizard::Wizard;
use crate::state::Deadline;

#[derive(Debug, Default)]
pub struct State {
    /// The ask the wizard's answers belong to.
    pub(super) wizard_for: Option<String>,
    pub wizard: Wizard,
    /// The ask that last took keyboard focus, so it takes it once.
    pub(super) focused_for: Option<String>,
    /// The plan that was last announced.
    pub(super) announced_plan: Option<String>,
    /// The ask whose answer is on its way to the daemon.
    pub sending: Option<String>,
    /// Why the last answer did not go through.
    pub error: Option<String>,
    /// The ask that is folded to one line, so the chat behind it can be read.
    pub(super) folded_for: Option<String>,
    /// Shortcut keys answer the banner. False for a moment after it takes
    /// focus (see `PROMPT_KEY_GRACE`).
    pub(super) armed: bool,
    pub(super) arming: Deadline,
}

impl State {
    /// Whether ask `id` is folded. An ask that comes after it is not.
    #[must_use]
    pub fn is_folded(&self, id: &str) -> bool {
        self.folded_for.as_deref() == Some(id)
    }

    /// Whether the answer to ask `id` is on its way.
    #[must_use]
    pub fn is_sending(&self, id: &str) -> bool {
        self.sending.as_deref() == Some(id)
    }
}
