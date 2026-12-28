//! Turning one projection into the rows the timeline shows.
//!
//! The steps, in order:
//! 1. decode every item into a [`Row`];
//! 2. drop rows the timeline does not show ([`Row::is_shown`]);
//! 3. put each row under the row that spawned it, so a subagent's work
//!    reads as its own conversation and not as the main agent talking;
//! 4. drop the answer a pending plan was lifted from, which the plan card
//!    already shows.
//!
//! All of it is plain data in, plain data out, so it runs off the UI thread.

use std::collections::{HashMap, HashSet};

use archductor_core::archcar::protocol::{ArchcarProjectionItem, ArchcarTurnTiming};

use super::generation::SessionFacts;
use super::row::{LocalMoment, Row, RowKind, RowShape, RowStatus, StreamState, Worked};

/// The rows to show, and what was counted on the way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    /// Top-level rows, oldest first, each with its nested rows.
    pub rows: Vec<Row>,
    /// How many top-level rows the daemon sent, shown or not. The daemon's
    /// total minus this is how many older rows can still be asked for.
    pub fetched_top_level: usize,
}

impl Timeline {
    /// `plan`: the text of a plan waiting for approval, when there is one.
    #[must_use]
    pub fn build(items: Vec<ArchcarProjectionItem>, plan: Option<&str>) -> Self {
        let all: HashSet<&str> = items.iter().map(|item| item.id.as_str()).collect();
        let fetched_top_level = items
            .iter()
            .filter(|item| parent_in(&all, &item.id, item.parent_id.as_deref()).is_none())
            .count();

        let shown: Vec<(Option<String>, Row)> = items
            .into_iter()
            .map(|mut item| (item.parent_id.take(), Row::from_item(item)))
            .filter(|(_, row)| row.is_shown())
            .collect();
        let ids: HashSet<String> = shown.iter().map(|(_, row)| row.id.clone()).collect();
        let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();

        let mut top = Vec::new();
        let mut children: HashMap<String, Vec<Row>> = HashMap::new();
        for (parent, row) in shown {
            match parent_in(&ids, &row.id, parent.as_deref()) {
                Some(parent) => children.entry(parent.to_owned()).or_default().push(row),
                None => top.push(row),
            }
        }
        for row in &mut top {
            adopt(row, &mut children);
        }
        // Rows left over name each other as parents in a loop. Show them
        // rather than lose them.
        let mut stranded: Vec<Row> = children.into_values().flatten().collect();
        stranded.sort_by(|a, b| a.id.cmp(&b.id));
        top.extend(stranded);

        if let Some(plan) = plan {
            drop_plan_source(&mut top, plan);
        }
        Self {
            rows: top,
            fetched_top_level,
        }
    }

    /// Put how long each turn took on the answer that ends it.
    ///
    /// The agent can work more than once on one message: it answers, and
    /// again when something it left in the background is done. The answer
    /// the reader is left with says how long all of it took, from when the
    /// first began to when the last ended, and the model if all used one.
    ///
    /// `utc_offset` says how far the reader's time is ahead of UTC at a
    /// moment, both in seconds.
    pub fn time_turns(
        &mut self,
        turns: &[ArchcarTurnTiming],
        mut utc_offset: impl FnMut(i64) -> Option<i64>,
    ) {
        let is_user = |row: &Row| row.kind == RowKind::User;
        for turn in turns {
            let reached = |row: &Row| row.timeline_seq.is_some_and(|seq| seq <= turn.ended_seq);
            let Some(last) = self.rows.iter().rposition(reached) else {
                continue;
            };
            let before = self.rows.iter().take(last + 1).rposition(is_user);
            let from = before.map_or(0, |message| message + 1);
            let answer = self
                .rows
                .iter_mut()
                .skip(from)
                .take_while(|row| !is_user(row))
                .filter(|row| is_answer(row))
                .last();
            if let Some(answer) = answer {
                let earlier = answer.took_ms.is_some().then(|| answer.worked.take());
                answer.worked = worked(turn, &mut utc_offset).and_then(|own| match earlier {
                    None => Some(own),
                    // One that is not known leaves the whole unknown.
                    Some(earlier) => earlier.map(|earlier| Worked {
                        started: earlier.started,
                        ended: own.ended,
                        model: own
                            .model
                            .filter(|model| earlier.model.as_ref() == Some(model)),
                    }),
                });
                let took = answer.took_ms.unwrap_or_default();
                answer.took_ms = Some(took.saturating_add(turn.duration_ms));
                answer.seal();
            }
        }
    }
}

fn worked(
    turn: &ArchcarTurnTiming,
    utc_offset: &mut impl FnMut(i64) -> Option<i64>,
) -> Option<Worked> {
    let ended_ms = turn.ended_at_ms?;
    let started_ms = ended_ms.checked_sub_unsigned(turn.duration_ms)?;
    let mut local = |at_ms: i64| {
        let at = at_ms.div_euclid(1_000);
        utc_offset(at).map(|utc_offset| LocalMoment { at, utc_offset })
    };
    Some(Worked {
        started: local(started_ms)?,
        ended: local(ended_ms)?,
        model: turn.model.clone(),
    })
}

/// A whole answer of the agent's own, which a chat can be forked at.
fn is_answer(row: &Row) -> bool {
    row.kind == RowKind::Assistant
        && row.stream == StreamState::Complete
        && row.timeline_seq.is_some()
}

/// The parent to nest under: one that is in the list and is not the row.
fn parent_in<'a>(ids: &HashSet<&str>, id: &str, parent: Option<&'a str>) -> Option<&'a str> {
    parent.filter(|parent| *parent != id && ids.contains(parent))
}

fn adopt(row: &mut Row, children: &mut HashMap<String, Vec<Row>>) {
    let Some(mut own) = children.remove(&row.id) else {
        return;
    };
    for child in &mut own {
        adopt(child, children);
    }
    row.children = own;
    row.seal();
}

/// A plan is not sent in addition to the agent's answer: for some agents it
/// *is* the answer, stored twice. Only the newest match goes; an agent that
/// repeated itself said both things, and only the last became the plan.
fn drop_plan_source(rows: &mut Vec<Row>, plan: &str) {
    let plan = plan.trim();
    if plan.is_empty() {
        return;
    }
    let source = rows
        .iter()
        .rposition(|row| row.kind == RowKind::Assistant && row.body.trim() == plan);
    if let Some(index) = source {
        rows.remove(index);
    }
}

/// The room above a row. Turns are grouped by spacing alone: prose stands
/// apart, and a run of event rows closes up into one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spacing {
    /// The first row: nothing above it.
    None,
    /// A message or a thought.
    Prose,
    /// The first event row of a run.
    EventRun,
    /// An event row right under another.
    EventStack,
    /// A thought right under an event row.
    ThoughtAfterEvent,
}

/// The spacing above a row of shape `this` that follows `previous`.
#[must_use]
pub const fn spacing(previous: Option<RowShape>, this: RowShape) -> Spacing {
    match (previous, this) {
        (None, _) => Spacing::None,
        (Some(RowShape::Event), RowShape::Event) => Spacing::EventStack,
        (Some(_), RowShape::Event) => Spacing::EventRun,
        (Some(RowShape::Event), RowShape::Reasoning) => Spacing::ThoughtAfterEvent,
        (Some(_), _) => Spacing::Prose,
    }
}

/// Whether a row should read as still running.
///
/// An interrupted turn leaves its tool rows marked running, so once the
/// agent is idle they stop. A background task is the exception: it outlives
/// the turn that started it and runs for as long as the session does.
#[must_use]
pub fn is_running(row: &Row, session: Option<&SessionFacts>) -> bool {
    if row.status != RowStatus::Running {
        return false;
    }
    let Some(session) = session else {
        return false;
    };
    if let Some(task) = &row.task {
        // An agent that died left it marked running, and the next one of the
        // chat knows nothing of it.
        return task.session_id == Some(session.id);
    }
    row.kind == RowKind::Background || row.background_agent || !session.ready
}

/// The row with this id, however deep it is nested.
#[must_use]
pub fn find<'a>(rows: &'a [Row], id: &str) -> Option<&'a Row> {
    rows.iter().find_map(|row| {
        if row.id == id {
            Some(row)
        } else {
            find(&row.children, id)
        }
    })
}

/// The top-level row that `id` is in or under: what the list can scroll to.
#[must_use]
pub fn top_level<'a>(rows: &'a [Row], id: &str) -> Option<&'a Row> {
    rows.iter()
        .find(|row| row.id == id || find(&row.children, id).is_some())
}

/// What the live agent left running behind its turn, in the order of the
/// chat: commands, and subagents, wherever they were started.
#[must_use]
pub fn background_work<'a>(rows: &'a [Row], session: Option<&SessionFacts>) -> Vec<&'a Row> {
    let mut work = Vec::new();
    collect_background(rows, session, &mut work);
    work
}

fn collect_background<'a>(
    rows: &'a [Row],
    session: Option<&SessionFacts>,
    work: &mut Vec<&'a Row>,
) {
    for row in rows {
        if row.task.is_some() && is_running(row, session) {
            work.push(row);
        }
        collect_background(&row.children, session, work);
    }
}

/// Indexes of the rows that end a finished turn: the last whole answer
/// before the reader's next message. A chat can be forked at these.
///
/// A following message proves the turn before it ended; the newest turn
/// counts only when `idle`. `leading_user_turn`: the first row is already
/// inside a turn whose opening message is older than the rows held.
#[must_use]
pub fn turn_ends(rows: &[Row], idle: bool, leading_user_turn: bool) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut in_turn = leading_user_turn;
    let mut candidate = None;
    for (index, row) in rows.iter().enumerate() {
        if row.kind == RowKind::User {
            ends.extend(candidate.take());
            in_turn = true;
        } else if in_turn && is_answer(row) {
            candidate = Some(index);
        }
    }
    if idle {
        ends.extend(candidate);
    }
    ends
}

/// Whether the row at `index` ends a finished turn: [`turn_ends`] asked of
/// one row. It looks only as far as the turn reaches, so a list can ask it
/// of each row it draws without walking the whole chat.
#[must_use]
pub fn ends_turn(rows: &[Row], index: usize, idle: bool, leading_user_turn: bool) -> bool {
    if !rows.get(index).is_some_and(is_answer) {
        return false;
    }
    let mut before = rows.iter().take(index).rev();
    if !leading_user_turn && !before.any(|row| row.kind == RowKind::User) {
        return false;
    }
    for later in rows.iter().skip(index + 1) {
        if later.kind == RowKind::User {
            return true;
        }
        if is_answer(later) {
            return false;
        }
    }
    idle
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
pub(crate) mod tests;
