//! What the app knows about chats. Lives at `app.screens.workspace.chat`.

use std::collections::{HashMap, VecDeque};

use archductor_core::archcar::protocol::QueuedArchcarInput;
use archductor_core::provider_interactions::ProviderInteractionRecord;

use super::cards::Cards;
use super::pull::{CutOff, LastSaid, Limit, Pulled};
use super::rows::transcript;
use super::scroll::Scroll;
use super::sync::Sync;
use crate::domain::WorkspaceId;
use crate::domain::chat::rail::Mark;
use crate::domain::chat::tunables::WINDOW_SIZE;
use crate::domain::chat::{
    Approval, Generation, Plan, Row, SessionFacts, busy, generation, text,
};

/// How many chats keep their rows in memory. Older ones keep their place
/// and are read again when shown.
pub const CHATS_HELD: usize = 8;

/// Whether a list or a chat has been read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Load {
    /// Nothing has arrived yet.
    #[default]
    Pending,
    Ready,
    /// The last read failed, with the reason written for people. Anything
    /// read before it is kept.
    Failed(String),
}

/// Where a chat's agent session stands, beyond what the daemon reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Ready,
    /// A message was sent and no session has been announced yet.
    Launching,
    /// The session failed, with the daemon's message.
    Failed(String),
    /// A usage limit refused the turn, with the daemon's message.
    Limited(String),
}

/// A message typed here that the daemon has not shown back yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub row: Row,
    /// The newest message the chat held when this one was sent. Only a
    /// newer message can be this one coming back.
    after_message: i64,
}

/// Where a chat lives, which its reader's place is remembered with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Home {
    /// The chat has not been on screen in this run. Its reader is still
    /// where an earlier run left them.
    #[default]
    Unseen,
    /// It has, before it was known where it lives.
    Unknown,
    /// `None` for the chat of an Archductor.
    In(Option<WorkspaceId>),
}

/// One chat.
#[derive(Debug, Default)]
pub struct Chat {
    pub thread_id: i64,
    pub load: Load,
    /// The daemon's rows, oldest first.
    pub rows: Vec<Row>,
    pub pending: Vec<Pending>,
    /// The reader's messages among `rows`, for the rail.
    pub marks: Vec<Mark>,
    /// Changes when a row already in the list changes key or place, as
    /// opposed to rows being added at the end.
    pub keys_version: u64,
    /// Older rows the daemon has and this chat has not asked for.
    pub withheld: usize,
    /// The first row is inside a turn whose opening message is older.
    pub leading_user_turn: bool,
    pub active_subagents: usize,
    /// How many top-level rows to ask for.
    pub limit: usize,
    pub queue: Vec<QueuedArchcarInput>,
    /// Questions and approvals waiting on the reader.
    pub interactions: Vec<ProviderInteractionRecord>,
    pub plan: Plan,
    pub approval: Approval,
    pub session: Option<SessionFacts>,
    pub phase: Phase,
    /// The usage limit that stops the chat, and its reset once that has passed.
    pub usage_limit: Option<Limit>,
    pub limit_over: Option<i64>,
    /// Its last turn was cut off and can be resumed.
    pub cut_off: Option<CutOff>,
    pub sync: Sync,
    pub scroll: Scroll,
    pub(super) home: Home,
    /// The first row on screen.
    pub top_row: usize,
    /// The height of the scroll viewport, for laying out the rail.
    pub viewport_height: f32,
    /// When the agent last left idle, on the window's clock.
    pub busy_since: Option<f64>,
    /// The agent has been starting for long enough to say so.
    pub slow_start: bool,
    /// What the reader has opened, and the pictures fetched.
    pub cards: Cards,
    /// The ask on show: its answers so far, and whether one is being sent.
    pub prompt: super::prompts::State,
    pub find: super::find::State,
    newest_message: i64,
    next_local_id: u64,
    /// The newest thing a person said, as last read.
    last_said: Option<String>,
    /// What that was when the session failed.
    failed_on: Option<String>,
    /// What a usage limit said while an earlier failure was still on show.
    limited_since: Option<String>,
    /// A read that began before the failure has yet to land. It cannot say
    /// what came after.
    failure_unread: bool,
}

impl Chat {
    #[must_use]
    pub fn new(thread_id: i64) -> Self {
        Self {
            thread_id,
            limit: WINDOW_SIZE,
            ..Self::default()
        }
    }

    /// Rows on screen: the daemon's, then messages still being sent.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.rows.len() + self.pending.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[must_use]
    pub fn row(&self, index: usize) -> Option<&Row> {
        self.rows.get(index).or_else(|| {
            self.pending
                .get(index.checked_sub(self.rows.len())?)
                .map(|pending| &pending.row)
        })
    }

    /// Whether a row with this element key is in the chat.
    #[must_use]
    pub fn has_row_key(&self, key: &str) -> bool {
        self.row_ids().any(|id| super::keys::row(id) == key)
    }

    fn row_ids(&self) -> impl Iterator<Item = &str> {
        self.rows
            .iter()
            .chain(self.pending.iter().map(|pending| &pending.row))
            .map(|row| row.id.as_str())
    }

    #[must_use]
    pub fn generation(&self) -> Generation {
        generation(
            self.session.as_ref(),
            self.phase == Phase::Launching,
            !self.interactions.is_empty(),
        )
    }

    /// What decides whether the chat as a whole is working.
    #[must_use]
    pub fn busy_facts(&self) -> busy::Facts {
        busy::Facts {
            session: self.session,
            launching: self.phase == Phase::Launching,
            blocked_on_user: !self.interactions.is_empty(),
            active_subagents: self.active_subagents,
        }
    }

    /// Whether what the chat holds is current: read, with nothing newer on
    /// its way.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.load == Load::Ready && self.sync.settled()
    }

    /// A plan is waiting for approval, so the chat is not a new one even
    /// when it has no rows.
    #[must_use]
    pub fn has_pending_plan(&self) -> bool {
        self.interactions.iter().any(super::pull::is_plan)
    }

    /// Show `text` at once, as a message on its way.
    pub fn add_pending(&mut self, text: &str) {
        self.next_local_id += 1;
        let id = format!("local-{}-{}", self.thread_id, self.next_local_id);
        self.pending.push(Pending {
            row: Row::local(id, text),
            after_message: self.newest_message,
        });
        if self.session.is_none() {
            self.phase = Phase::Launching;
        }
        self.scroll.rows_changed();
        self.note_rows();
    }

    /// The agent session failed, with the daemon's message. It stays said
    /// until the next message, a restart, or the person dismisses it.
    pub(super) fn fail(&mut self, message: String) {
        self.failed_as(Phase::Failed(message));
    }

    /// A usage limit refused the turn, with the daemon's message. A failure on
    /// show stays: the card about the limit speaks for this one, and only a
    /// newer message takes the other down.
    pub(super) fn fail_at_limit(&mut self, message: String) {
        if matches!(self.phase, Phase::Failed(_)) {
            self.limited_since = Some(message);
        } else {
            self.failed_as(Phase::Limited(message));
        }
    }

    fn failed_as(&mut self, phase: Phase) {
        self.phase = phase;
        self.limited_since = None;
        self.failed_on.clone_from(&self.last_said);
        self.failure_unread = self.sync.in_flight();
    }

    /// Take the failure down once a message has been sent after it, from
    /// here, the queue or another device. Being ready for the next message
    /// is not that: an agent whose turn failed reports ready at once. Nor is
    /// a message this window had not read yet when its turn failed, which
    /// has the failure after it.
    fn retire_failure(&mut self, last_said: Option<LastSaid>) {
        let Some(last_said) = last_said else {
            // Nobody had said anything when it failed, so the first message
            // is a newer one. One on its way from here is the one that failed.
            self.failure_unread &= !self.pending.is_empty();
            return;
        };
        let stale = std::mem::take(&mut self.failure_unread);
        // It failed while the chat was being read for the first time. What
        // that read ends with is what failed, unless it came after.
        if stale && self.last_said.is_none() && !last_said.follows_failure {
            self.failed_on = Some(last_said.id.clone());
        }
        let another = self.failed_on.as_ref() != Some(&last_said.id);
        let failed = matches!(self.phase, Phase::Failed(_) | Phase::Limited(_));
        if failed && !stale && another {
            if !last_said.failed {
                self.phase = Phase::Ready;
            } else if let Some(message) = self.limited_since.take() {
                // It was the newer message that ran into the limit.
                self.phase = Phase::Limited(message);
                self.failed_on = Some(last_said.id.clone());
            }
        }
        self.last_said = Some(last_said.id);
    }

    /// The rows changed: tell what is kept beside them.
    fn note_rows(&mut self) {
        let rows = self.rows.iter().chain(self.pending.iter().map(|pending| &pending.row));
        self.cards.rows_changed(transcript::build(rows));
    }

    /// Take in one read of the chat.
    pub fn apply(&mut self, pulled: Pulled) {
        let before: Vec<String> = self.row_ids().map(str::to_owned).collect();

        self.retire_pending(&pulled.user_messages);
        self.newest_message = self.newest_message.max(pulled.newest_message);
        self.withheld = pulled
            .total_top_level
            .saturating_sub(pulled.timeline.fetched_top_level);
        self.rows = pulled.timeline.rows;
        self.marks = pulled.marks;
        self.leading_user_turn = pulled.leading_user_turn;
        self.active_subagents = pulled.active_subagents;
        self.queue = pulled.queue;
        self.approval = pulled.approval;
        if let Some(interactions) = pulled.interactions {
            self.interactions = interactions;
        }
        if let Some(plan) = pulled.plan {
            self.plan = plan;
        }
        self.session = pulled.session;
        self.usage_limit = pulled.limit;
        self.cut_off = pulled.cut_off;
        if self.session.is_some() && self.phase == Phase::Launching {
            self.phase = Phase::Ready;
        }
        self.retire_failure(pulled.last_said);
        self.load = Load::Ready;

        let appended_only = {
            let mut after = self.row_ids();
            before.iter().all(|id| after.next() == Some(id.as_str()))
        };
        if !appended_only {
            self.keys_version += 1;
        }
        if !appended_only || before.len() != self.len() {
            self.scroll.rows_changed();
        } else {
            self.scroll.release_hold();
        }
        self.note_rows();
    }

    /// Drop each pending message the daemon now holds: a message of the
    /// reader's, newer than the send, with the same text. Each daemon
    /// message retires at most one, so sending the same text twice shows
    /// two bubbles until both come back.
    fn retire_pending(&mut self, user_messages: &[(i64, String)]) {
        let mut claimed = Vec::new();
        self.pending.retain(|pending| {
            let arrived = user_messages.iter().find(|(id, body)| {
                *id > pending.after_message
                    && !claimed.contains(id)
                    && text::visible(body) == pending.row.body
            });
            match arrived {
                Some((id, _)) => {
                    claimed.push(*id);
                    false
                }
                None => true,
            }
        });
    }

    /// Forget the rows. The chat keeps its place and is read again when
    /// shown.
    fn release(&mut self) {
        self.rows = Vec::new();
        self.marks = Vec::new();
        self.keys_version += 1;
        self.load = Load::Pending;
        self.note_rows();
    }
}

/// Every chat the app has opened. Which chat a pane shows is not kept here:
/// the workspace screen owns that and says which are on screen.
#[derive(Debug, Default)]
pub struct State {
    pub(super) chats: HashMap<i64, Chat>,
    /// The chats drawn last frame.
    pub(super) on_screen: Vec<i64>,
    /// Those of them that something stood in front of.
    pub(super) covered: Vec<i64>,
    /// Chats holding rows, most recently shown first.
    recent: VecDeque<i64>,
}

impl State {
    #[must_use]
    pub fn chat(&self, thread_id: i64) -> Option<&Chat> {
        self.chats.get(&thread_id)
    }

    /// Every chat the app has opened, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = &Chat> {
        self.chats.values()
    }

    /// The chat for `thread_id`, created on first use, marked as the most
    /// recently shown. Chats beyond [`CHATS_HELD`] give up their rows,
    /// unless an agent is live in them.
    pub(super) fn show(&mut self, thread_id: i64) -> &mut Chat {
        self.recent.retain(|held| *held != thread_id);
        self.recent.push_front(thread_id);
        let mut kept = 0;
        let chats = &mut self.chats;
        self.recent.retain(|held| {
            kept += 1;
            let Some(chat) = chats.get_mut(held) else {
                return false;
            };
            if kept <= CHATS_HELD || chat.session.is_some() {
                return true;
            }
            chat.release();
            false
        });
        self.chats
            .entry(thread_id)
            .or_insert_with(|| Chat::new(thread_id))
    }
}
