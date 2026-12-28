//! What the composer holds. Lives at `app.screens.workspace.composer`.

use std::collections::HashMap;

use archductor_core::session_kind::SessionKind;
use archductor_core::skills::Skill;

use super::super::files::Files;
use super::draft::Draft;
use super::mention::Choice;
use crate::daemon::DaemonId;
use crate::domain::chat::Effort;
use crate::domain::fuzzy::Memo;
use crate::state::Resource;

/// Whose draft: chat ids repeat across machines, so the machine is part of
/// the name. The last part is the queued message being edited, if one is.
pub type DraftKey = (DaemonId, i64, Option<i64>);

/// Every unsent message: the drafts by chat, and the messages on their way
/// to the daemon, which come back as drafts if it refuses them. Kept in
/// memory only.
/// A workspace's files, as mentions search them.
#[derive(Debug, Clone)]
pub struct Mentionable {
    pub files: Files,
    /// What the menu offered for the letters last typed.
    pub offered: Memo<Vec<Choice>>,
}

#[derive(Default)]
pub struct Drafts {
    by_chat: HashMap<DraftKey, Draft>,
    sending: HashMap<u64, (DraftKey, Draft)>,
    next_ticket: u64,
    /// The queued message each chat was editing when the screens were built
    /// anew. Its text is among the drafts.
    edits: HashMap<(DaemonId, i64), Editing>,
}

impl Drafts {
    /// Whatever was on its way to the daemon will not be answered.
    pub fn forget_answers(&mut self) {
        for editing in self.edits.values_mut() {
            editing.saving = false;
        }
    }
}

/// What the banner above the input reports. The agent session failing is
/// not here: that is the chat's own `Phase::Failed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// A message could not be sent, with why. It is back in the input.
    Send(String),
    /// Plan mode, ask mode or a restart was refused, with why.
    Change(String),
    /// A queued message could not be saved, with why. It is still in the input.
    Edit(String),
    /// The message being edited left the queue. What was written is in the
    /// input.
    Late,
}

/// The queued message that is in a chat's input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Editing {
    pub queue_id: i64,
    /// It is on its way to the daemon.
    pub saving: bool,
}

/// How the chat should run, as chosen here while it had no agent session
/// to tell. Sent when one starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub fast: Option<bool>,
}

impl Choices {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.model.is_none() && self.effort.is_none() && self.fast.is_none()
    }
}

/// What the composer knows about one chat, beyond its draft.
#[derive(Debug, Default)]
pub struct ChatState {
    pub owed: Choices,
    pub problem: Option<Problem>,
    pub editing: Option<Editing>,
    /// The highlighted row of the mention menu.
    pub menu_cursor: usize,
    /// The person closed the menu for the mention being typed.
    pub menu_dismissed: bool,
    /// How much of the agent's context window is used, in percent.
    pub context_used: Resource<Option<u8>>,
}

/// An agent a chat can run, as the daemon lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub kind: SessionKind,
    pub name: String,
}

#[derive(Default)]
pub struct State {
    drafts: Drafts,
    /// Drawn for a chat nobody has typed in.
    blank: Draft,
    pub(super) chats: HashMap<i64, ChatState>,
    /// The commands and skills of this machine.
    pub skills: Resource<Vec<Skill>>,
    /// The agents this machine can run.
    pub agents: Resource<Vec<Agent>>,
    /// The paths of each workspace a file was mentioned in, by name.
    pub files: HashMap<String, Resource<Mentionable>>,
    /// The chats whose composer was drawn last frame.
    pub(super) on_screen: Vec<i64>,
}

impl State {
    #[must_use]
    pub fn draft(&self, key: &DraftKey) -> &Draft {
        self.drafts.by_chat.get(key).unwrap_or(&self.blank)
    }

    pub fn draft_mut(&mut self, key: DraftKey) -> &mut Draft {
        self.drafts.by_chat.entry(key).or_default()
    }

    /// Take the draft to send it, leaving the input empty. The ticket
    /// returned gives it back with [`unsent`](Self::unsent) if the daemon
    /// refuses it, or forgets it with [`delivered`](Self::delivered).
    pub fn take_draft(&mut self, key: &DraftKey) -> u64 {
        let draft = self.draft_mut(key.clone());
        let mut fresh = Draft::default();
        fresh.edit.focused = draft.edit.focused;
        let taken = std::mem::replace(draft, fresh);
        self.drafts.next_ticket += 1;
        let ticket = self.drafts.next_ticket;
        self.drafts.sending.insert(ticket, (key.clone(), taken));
        ticket
    }

    pub fn delivered(&mut self, ticket: u64) {
        self.drafts.sending.remove(&ticket);
    }

    /// The message behind `ticket` was not sent: put it back in its chat's
    /// input.
    pub fn unsent(&mut self, ticket: u64) {
        if let Some((key, draft)) = self.drafts.sending.remove(&ticket) {
            self.draft_mut(key).restore(draft);
        }
    }

    /// Forget drafts with nothing in them.
    pub fn prune(&mut self) {
        let drafts = &mut self.drafts.by_chat;
        drafts.retain(|_, draft| !draft.edit.text.is_empty() || draft.edit.focused);
    }

    #[must_use]
    pub fn chat(&self, thread_id: i64) -> Option<&ChatState> {
        self.chats.get(&thread_id)
    }

    /// The queued message in the input of chat `thread_id`.
    #[must_use]
    pub fn editing(&self, thread_id: i64) -> Option<&Editing> {
        self.chat(thread_id)?.editing.as_ref()
    }

    pub fn chat_mut(&mut self, thread_id: i64) -> &mut ChatState {
        self.chats.entry(thread_id).or_default()
    }

    /// The unsent messages on machine `leaving`, to carry across a switch of
    /// machine or a fresh start.
    pub fn take_drafts(&mut self, leaving: &DaemonId) -> Drafts {
        for (thread_id, chat) in &mut self.chats {
            if let Some(editing) = chat.editing.take() {
                self.drafts.edits.insert((leaving.clone(), *thread_id), editing);
            }
        }
        std::mem::take(&mut self.drafts)
    }

    /// Put them back, with the queued messages that were being edited on
    /// machine `arriving` in their inputs again.
    pub fn put_drafts(&mut self, drafts: Drafts, arriving: &DaemonId) {
        self.drafts = drafts;
        let edits = std::mem::take(&mut self.drafts.edits);
        for ((daemon, thread_id), editing) in edits {
            if daemon == *arriving {
                self.chat_mut(thread_id).editing = Some(editing);
            } else {
                self.drafts.edits.insert((daemon, thread_id), editing);
            }
        }
    }
}
