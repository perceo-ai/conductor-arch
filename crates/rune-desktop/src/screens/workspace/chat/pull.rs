//! One read of a chat: five requests, decoded off the UI thread.
//!
//! The daemon's events carry ids only, so every change is answered by
//! reading the chat again. Five requests per read is what the protocol
//! offers today; CLEANUP.md §3 asks the daemon for one.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use archductor_core::archcar::protocol::{
    ArchcarChatLiveSession, ArchcarProjectionItem, ArchcarRequest, ArchcarResponse,
    QueuedArchcarInput,
};
use archductor_core::provider_interactions::ProviderInteractionRecord;
use archductor_core::turn_stop::{CONTINUE_INPUT, ChatStop, TurnStopCause, local_utc_offset};

use crate::daemon::{DaemonError, Transport};
use crate::domain::chat::rail::{self, Mark};
use crate::domain::chat::row::is_watch_update;
use crate::domain::chat::{
    Approval, AskKind, Plan, RowKind, RowStatus, SessionFacts, Timeline,
};
use crate::expect_response;

/// The wire value of the role of a message the reader sent.
const USER_ROLE: &str = "user";

/// Everything one read brings back, already decoded.
#[derive(Debug, Clone)]
pub struct Pulled {
    pub timeline: Timeline,
    pub marks: Vec<Mark>,
    /// Top-level rows in the whole chat, held or not.
    pub total_top_level: usize,
    pub leading_user_turn: bool,
    pub active_subagents: usize,
    pub queue: Vec<QueuedArchcarInput>,
    pub session: Option<SessionFacts>,
    pub approval: Approval,
    /// The reader's messages, `(id, text)`, for retiring pending ones.
    pub user_messages: Vec<(i64, String)>,
    /// The id of the newest message of any kind.
    pub newest_message: i64,
    /// The newest thing a person said, for telling whether the chat has
    /// moved on since a failure.
    pub last_said: Option<LastSaid>,
    /// `None` when this part of the read failed: keep what was known.
    pub interactions: Option<Vec<ProviderInteractionRecord>>,
    pub plan: Option<Plan>,
    /// The usage limit that stops the chat. `None` too when the daemon
    /// cannot say, so that a failure is never hidden behind a guess.
    pub limit: Option<Limit>,
    /// The turn that was cut off, when nobody has resumed it.
    pub cut_off: Option<CutOff>,
}

/// The messages that wait in a chat's queue. An accepted offer to continue
/// waits there too, but the card about the usage limit speaks for it.
pub fn waiting(queue: &[QueuedArchcarInput]) -> impl Iterator<Item = &QueuedArchcarInput> {
    queue.iter().filter(|queued| queued.input != CONTINUE_INPUT)
}

/// A usage limit that stops a chat now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limit {
    pub stop: ChatStop,
    /// How far local time is ahead of UTC when it resets, in seconds.
    pub utc_offset: Option<i64>,
}

impl Limit {
    /// The one that stops chat `thread_id`, among `stops`.
    #[must_use]
    pub fn among(stops: Vec<ChatStop>, thread_id: i64) -> Option<Self> {
        let stop = stops.into_iter().find(|stop| {
            stop.thread_id == thread_id
                && stop.cause == TurnStopCause::UsageLimit
                && stop.cleared_at.is_none()
        })?;
        let utc_offset = stop.resets_at.and_then(local_utc_offset);
        Some(Self { stop, utc_offset })
    }
}

/// A chat whose turn was cut off because its agent or the service ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutOff {
    pub stop: ChatStop,
    /// How many other chats are resumed when all are.
    pub others: usize,
}

impl CutOff {
    /// That of chat `thread_id`, among `stops`.
    #[must_use]
    pub fn among(stops: &[ChatStop], thread_id: i64) -> Option<Self> {
        let cut_off = |stop: &&ChatStop| {
            stop.cause == TurnStopCause::Interrupted && stop.cleared_at.is_none()
        };
        let own = |stop: &&ChatStop| stop.thread_id == thread_id;
        let stop = stops.iter().filter(cut_off).find(own)?.clone();
        let others = stops.iter().filter(cut_off);
        let others = others
            .filter(|stop| !own(stop) && stop.can_continue && !stop.cut_off_again)
            .count();
        Some(Self { stop, others })
    }
}

/// The newest message a person sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSaid {
    /// Its row.
    pub id: String,
    /// Its turn failed: the daemon keeps a failed status after it, and the
    /// agent has said nothing since. A status from the turn before can land
    /// after it too, and an answer then shows that it went well.
    pub failed: bool,
    /// There is a failed status between it and the message before it.
    pub follows_failure: bool,
}

/// Find it among `items`, oldest first. A watch update arrives as a message
/// too, but nobody sent it.
fn last_said(items: &[ArchcarProjectionItem]) -> Option<LastSaid> {
    let mut found: Option<LastSaid> = None;
    let (mut failed, mut answered) = (false, false);
    for item in items.iter().rev() {
        match RowKind::from_wire(&item.render_class) {
            RowKind::User if !is_watch_update(item) => {
                if found.is_some() {
                    break;
                }
                let id = item.id.clone();
                found = Some(LastSaid { id, failed, follows_failure: false });
            }
            RowKind::Assistant => answered = true,
            RowKind::Status if RowStatus::from_wire(&item.status) == RowStatus::Failed => {
                if let Some(last_said) = &mut found {
                    last_said.follows_failure = true;
                    break;
                }
                failed |= !answered;
            }
            _ => {}
        }
    }
    found
}

/// Whether `interaction` is a plan waiting for approval.
#[must_use]
pub fn is_plan(interaction: &ProviderInteractionRecord) -> bool {
    AskKind::of(interaction) == AskKind::Plan
}

/// How far this computer's time is ahead of UTC at `at`, both in seconds.
/// Looked up once for each quarter of an hour, which is as fine as clocks
/// change, so that reading a long chat again and again costs nothing here.
fn utc_offset(at: i64) -> Option<i64> {
    static KNOWN: Mutex<BTreeMap<i64, i64>> = Mutex::new(BTreeMap::new());
    let quarter = at.div_euclid(15 * 60);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(offset) = known.get(&quarter) {
        return Some(*offset);
    }
    let offset = local_utc_offset(at)?;
    known.insert(quarter, offset);
    Some(offset)
}

/// Read chat `thread_id`, asking for its newest `limit` top-level rows.
///
/// # Errors
/// When the messages or the rows cannot be read. The pending questions, the
/// plan and the usage limit are optional: a daemon that cannot answer them still has a chat
/// worth showing.
pub fn read(transport: &dyn Transport, thread_id: i64, limit: usize) -> Result<Pulled, DaemonError> {
    let snapshot = expect_response!(
        transport.send(ArchcarRequest::GetChatSnapshot {
            thread_id,
            include_provider_events: Some(false),
        })?,
        ArchcarResponse::ChatSnapshot { snapshot } => snapshot
    )?;
    let (items, total_top_level, active_subagents, leading_user_turn, turns) = expect_response!(
        transport.send(ArchcarRequest::GetChatProjection {
            thread_id,
            limit: Some(limit),
        })?,
        ArchcarResponse::ChatProjection {
            items,
            total_top_level,
            active_subagent_count,
            leading_user_turn,
            turns,
            ..
        } => (items, total_top_level, active_subagent_count, leading_user_turn, turns)
    )?;
    let interactions = transport
        .send(ArchcarRequest::ListProviderInteractions {
            thread_id: Some(thread_id),
            pending_only: true,
        })
        .and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::ProviderInteractions { interactions } => interactions
            )
        })
        .ok();
    let plan = transport
        .send(ArchcarRequest::GetChatPlan { thread_id })
        .and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::ChatPlan { plan_mode, plan_path, .. } => Plan {
                    planning: plan_mode,
                    path: plan_path,
                }
            )
        })
        .ok();
    let stops = transport
        .send(ArchcarRequest::ListChatStops { include_past: false })
        .and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatStops { stops } => stops)
        })
        .unwrap_or_default();
    let cut_off = CutOff::among(&stops, thread_id);
    let limit = Limit::among(stops, thread_id);

    let pending_plan = interactions
        .iter()
        .flatten()
        .find(|interaction| is_plan(interaction))
        .map(|interaction| interaction.detail.as_str());
    let last_said = last_said(&items);
    let mut timeline = Timeline::build(items, pending_plan);
    timeline.time_turns(&turns, utc_offset);
    let marks = rail::marks(&timeline.rows);
    let newest_message = snapshot
        .messages
        .iter()
        .map(|message| message.id)
        .max()
        .unwrap_or_default();
    let user_messages = snapshot
        .messages
        .into_iter()
        .filter(|message| message.role == USER_ROLE)
        .map(|message| (message.id, message.content))
        .collect();
    Ok(Pulled {
        timeline,
        marks,
        total_top_level,
        leading_user_turn,
        active_subagents,
        queue: snapshot.queued_inputs,
        session: snapshot.live_session.as_ref().map(session_facts),
        approval: Approval::from_wire(snapshot.approval_mode.as_deref()),
        user_messages,
        newest_message,
        last_said,
        interactions,
        plan,
        limit,
        cut_off,
    })
}

const fn session_facts(session: &ArchcarChatLiveSession) -> SessionFacts {
    SessionFacts {
        id: session.session_id,
        runtime: session.runtime_state,
        ready: session.ready,
    }
}
